import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { emit } from "@tauri-apps/api/event";
import { mockConvertFileSrc } from "@tauri-apps/api/mocks";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type {
  ChatEntry,
  CommandError,
  ConsentState,
  Decision,
  Discussion,
  DocumentDraft,
  DocumentSource,
  FeedItem,
  KnowledgeStatus,
  Mode,
  PackageFiles,
  ReportComparison,
  Settings,
} from "./api";
import { Shell } from "./Shell";
import {
  FAKE_SETTINGS,
  FIRST_CHAT,
  FRESH,
  GIVEN,
  PROJECT,
  REAL_SETTINGS,
  REFUSED,
  UNASKED,
  callsOf,
  mockWindow,
  stubPlayback,
} from "./test-backend";
import { editorRoot, textIn, typeOver } from "./test-editor";

const KEPT: Discussion = {
  remarks: [
    { kind: "question", text: "Почему ядро на Rust?", citations: [], at: "2026-12-09T10:00:00+02:00" },
    { kind: "answer", text: "Так решил автор.", citations: [], at: "2026-12-09T10:00:05+02:00" },
  ],
};

/** The first window of a file renders cold, past the 1 s default, when the whole suite loads the machine. */
const WINDOW_READY = { timeout: 5000 };

async function renderShell() {
  const user = userEvent.setup();
  const view = render(<Shell />);
  await screen.findByRole("button", { name: "Знания актуальны" }, WINDOW_READY);
  await waitFor(() => expect(screen.queryByText("Открываю чат…")).not.toBeInTheDocument(), WINDOW_READY);
  await screen.findByLabelText("Вопрос", {}, WINDOW_READY);
  return { user, ...view };
}

const leftPane = () => screen.getByRole("complementary", { name: "Чаты и файлы" });
const rightPane = () => screen.getByRole("complementary", { name: "Создать" });

/** Deletes a feed card through its menu: a right click, «Удалить», and «Удалить» again in «Удалить «…»?». */
async function deleteFromFeed(user: ReturnType<typeof userEvent.setup>, card: RegExp) {
  await user.pointer({ keys: "[MouseRight]", target: await within(rightPane()).findByRole("button", { name: card }) });
  await user.click(screen.getByRole("menuitem", { name: "Удалить" }));
  await user.click(within(screen.getByRole("alertdialog", { name: /^Удалить «/ })).getByRole("button", { name: "Удалить" }));
}

/** Renames a feed card through its menu: a right click, «Переименовать», the new name and Enter. */
async function renameInFeed(user: ReturnType<typeof userEvent.setup>, card: RegExp, name: string) {
  await user.pointer({ keys: "[MouseRight]", target: await within(rightPane()).findByRole("button", { name: card }) });
  await user.click(screen.getByRole("menuitem", { name: "Переименовать" }));
  const field = within(screen.getByRole("dialog", { name: /^Переименовать/ })).getByRole("textbox", { name: "Название" });
  await user.clear(field);
  await user.type(field, `${name}{Enter}`);
}

async function openSettings(user: ReturnType<typeof userEvent.setup>) {
  await user.click(screen.getByRole("button", { name: "Профиль и настройки" }));
  return screen.getByRole("dialog", { name: "Профиль и настройки" });
}

afterEach(() => {
  localStorage.clear();
});

describe("Shell", () => {
  describe("window", () => {
    it("puts chats and files on the left, the chat in the middle and «Создать» on the right", async () => {
      mockWindow();
      await renderShell();

      expect(within(leftPane()).getByText((_, element) => element?.classList.contains("wordmark") === true)).toHaveTextContent(
        /^LivingDocs$/,
      );
      expect(within(screen.getByRole("main")).getByRole("region", { name: "Чат с блокнотом" })).toBeInTheDocument();
      expect(within(rightPane()).getByRole("heading", { name: "Создать" })).toBeInTheDocument();
      expect(await within(rightPane()).findByRole("region", { name: "Лента" })).toBeInTheDocument();
    });

    it("shows the feed under «Создать» with the chat's actions in its row", async () => {
      mockWindow({
        project_feed: () => [
          { kind: "report", path: "docs/mismatches/2026-12-09-0930.md", at: "2026-12-09T09:30:00+02:00", chat: null, deletable: true },
        ],
      });
      await renderShell();

      const feed = await within(rightPane()).findByRole("region", { name: "Лента" });
      expect(await within(feed).findByText("2026-12-09-0930.md")).toBeInTheDocument();
      expect(within(feed).getByRole("button", { name: "Сводка" })).toBeInTheDocument();
      expect(within(feed).getByRole("button", { name: "Сверка" })).toBeInTheDocument();
      expect(within(feed).getByRole("button", { name: "Документ" })).toBeInTheDocument();
      expect(within(feed).getByRole("button", { name: "Видео" })).toBeInTheDocument();
      expect(within(screen.getByRole("main")).queryByRole("button", { name: "Сводка" })).not.toBeInTheDocument();
    });

    describe("the comparison", () => {
      const REPORT_FILE = "docs/mismatches/2026-12-09-0930.md";
      const comparison: ReportComparison = {
        path: REPORT_FILE,
        report: { started_at: "2026-12-09T09:30:00+02:00", commit: "abc1234def5678", pairs: [] },
        files: [],
        places_now: [],
        mismatches: [
          {
            mismatch: {
              kind: "contradiction",
              text: "Язык отчёта расходится.",
              places: [
                { layer: "client", package: "Документация заказчика", path: "docs/client/a.md", line_from: 6, line_to: 6, cited_text: "по-русски", footnotes: [1] },
                { layer: "tech_docs", package: "Спеки и тикеты", path: "docs/specs/b.md", line_from: 2, line_to: 2, cited_text: "in English", footnotes: [2] },
              ],
              silent: [],
            },
            places_now: [{ state: "changed" }, { state: "changed" }],
            verdict: null,
          },
        ],
      };

      const ATTACHED = "Язык отчёта расходится.";
      const attached = () => screen.queryByRole("list", { name: "Прикреплено к вопросу" });
      const feedWithReport = () => [
        { kind: "report" as const, path: REPORT_FILE, at: "2026-12-09T09:30:00+02:00", chat: null, deletable: true },
      ];
      const discuss = async (user: ReturnType<typeof userEvent.setup>) => {
        await user.click(await within(rightPane()).findByRole("button", { name: /^Открыть: Сверка/ }, WINDOW_READY));
        const view = await screen.findByRole("dialog", { name: "Сверка" });
        await user.click(await within(view).findByRole("button", { name: "Обсудить" }));
        expect(screen.queryByRole("dialog", { name: "Сверка" })).not.toBeInTheDocument();
      };

      it("attaches the mismatch to the open chat's question, unsent, and puts no text into it (С4в)", async () => {
        const calls = mockWindow({ project_feed: feedWithReport, compare_report: () => comparison });
        const { user } = await renderShell();

        await discuss(user);

        expect(attached()).toHaveTextContent(ATTACHED);
        expect(screen.getByLabelText("Вопрос")).toHaveValue("");
        expect(screen.getByLabelText("Вопрос")).toHaveFocus();
        expect(callsOf(calls, "ask_in_discussion")).toEqual([]);
      });

      it("attaches it to that chat once: coming back to it later does not attach it again", async () => {
        const first: ChatEntry = { ...FIRST_CHAT, title: "Про язык" };
        const second: ChatEntry = { ...FIRST_CHAT, id: "2", title: "Про сверку" };
        mockWindow({ chats: () => [first, second], project_feed: feedWithReport, compare_report: () => comparison });
        const { user } = await renderShell();
        await discuss(user);
        expect(attached()).toHaveTextContent(ATTACHED);

        await user.click(await within(leftPane()).findByRole("button", { name: second.title }));
        expect(await screen.findByRole("heading", { level: 1, name: second.title })).toBeInTheDocument();
        await user.click(within(leftPane()).getByRole("button", { name: first.title }));
        expect(await screen.findByRole("heading", { level: 1, name: first.title })).toBeInTheDocument();

        await waitFor(() => expect(attached()).not.toBeInTheDocument());
      });

      it("keeps a mismatch asked for before any chat is open for the chat that opens next", async () => {
        const waiting: { archived: boolean; resolve: (entries: ChatEntry[]) => void }[] = [];
        const openChats = () => waiting.splice(0).forEach(({ archived, resolve }) => resolve(archived ? [] : [FIRST_CHAT]));
        mockWindow({
          chats: ({ archived }) => new Promise<ChatEntry[]>((resolve) => waiting.push({ archived: archived === true, resolve })),
          project_feed: feedWithReport,
          compare_report: () => comparison,
        });
        const user = userEvent.setup();
        render(<Shell />);
        expect(await screen.findByText("Открываю чат…", {}, WINDOW_READY)).toBeInTheDocument();

        await discuss(user);
        await act(async () => openChats());

        await screen.findByLabelText("Вопрос", {}, WINDOW_READY);
        await waitFor(() => expect(attached()).toHaveTextContent(ATTACHED));
      }, 15000);

      it("sends who is right to the open chat, closes and shows it with the decision; unsent picks wait for the next opening (С3, С7)", async () => {
        const { mismatch } = comparison.mismatches[0];
        const kept: Discussion = { remarks: [] };
        const calls = mockWindow({
          project_feed: feedWithReport,
          compare_report: () => comparison,
          discussion: () => ({ remarks: [...kept.remarks] }),
          keep_decisions: ({ decisions }) => {
            const [decision] = decisions as Decision[];
            kept.remarks.push({ kind: "decision", text: "Договорённость: верно у заказчика", citations: [], at: "2026-12-09T10:00:00+02:00", decision });
            return null;
          },
        });
        const { user } = await renderShell();
        const openReport = async () => {
          await user.click(await within(rightPane()).findByRole("button", { name: /^Открыть: Сверка/ }));
          return screen.findByRole("dialog", { name: "Сверка" });
        };

        await user.click(await within(await openReport()).findByRole("radio", { name: "Верно: документация заказчика" }));
        await user.keyboard("{Escape}");
        expect(screen.queryByRole("dialog", { name: "Сверка" })).not.toBeInTheDocument();

        const again = await openReport();
        expect(await within(again).findByText("Не отправлено: верно у заказчика")).toBeInTheDocument();
        await user.click(within(again).getByRole("button", { name: "Отправить решение в чат" }));

        expect(await screen.findByText("Договорённость: верно у заказчика", { selector: ".chat-question" })).toBeInTheDocument();
        expect(screen.queryByRole("dialog", { name: "Сверка" })).not.toBeInTheDocument();
        expect(callsOf(calls, "keep_decisions")).toEqual([
          { root: PROJECT, chat: FIRST_CHAT.id, decisions: [{ mismatch, verdict: { by: "layer", layer: "client" } }] },
        ]);
        expect(within(await openReport()).queryByText(/Не отправлено/)).not.toBeInTheDocument();
      });
    });

    describe("the summary panel", () => {
      const SUMMARY_FILE = "docs/summaries/2026-12-09-1041.md";
      const second: ChatEntry = { ...FIRST_CHAT, id: "2", title: "Про сводки" };
      const summaryChat: Discussion = {
        remarks: [
          { kind: "question", text: "Что с ядром?", citations: [], at: "2026-12-09T10:00:00+02:00" },
          { kind: "answer", text: "Ядро готово.", citations: [], at: "2026-12-09T10:00:05+02:00" },
          { kind: "summary", text: "Всё сделано.", citations: [], at: "2026-12-09T10:41:00+02:00", file: SUMMARY_FILE },
        ],
      };
      const mockSummary = () =>
        mockWindow({
          chats: () => [FIRST_CHAT, second],
          discussion: ({ chat }) => (chat === second.id ? summaryChat : KEPT),
          project_feed: () => [{ kind: "summary", path: SUMMARY_FILE, at: "2026-12-09T10:41:00+02:00", chat: second.id, deletable: true }],
          open_created: ({ path }) => ({ path, kind: "report", page: null, before: "# Сводка проекта\n\nВсё сделано.", marked: null, after: "" }),
        });
      const openPanel = async (user: ReturnType<typeof userEvent.setup>) => {
        await user.click(await within(rightPane()).findByRole("button", { name: /^Открыть: Сводка/ }));
        return screen.findByRole("dialog", { name: "Сводка" });
      };

      it("reads a summary beside the open chat and its typed question, from its card and from the line of an old chat (С1б, С5д)", async () => {
        mockSummary();
        const { user } = await renderShell();
        const chatTitle = () => screen.getByRole("heading", { level: 1 });
        await screen.findByText("Так решил автор.");
        await user.type(screen.getByLabelText("Вопрос"), "Черновик вопроса");

        const panel = await openPanel(user);
        expect(await within(panel).findByRole("heading", { name: "Сводка проекта" })).toBeInTheDocument();
        expect(chatTitle()).toHaveTextContent(FIRST_CHAT.title);
        expect(screen.getByLabelText("Вопрос")).toHaveValue("Черновик вопроса");

        await user.click(within(panel).getByRole("button", { name: "Закрыть" }));
        expect(screen.queryByRole("dialog", { name: "Сводка" })).not.toBeInTheDocument();
        expect(chatTitle()).toHaveTextContent(FIRST_CHAT.title);
        expect(screen.getByLabelText("Вопрос")).toHaveValue("Черновик вопроса");

        await user.click(await within(leftPane()).findByRole("button", { name: second.title }));
        await user.click(await within(screen.getByRole("main")).findByRole("button", { name: "Сводка 09.12, 10:41" }));

        expect(await screen.findByRole("dialog", { name: "Сводка" })).toBeInTheDocument();
        expect(chatTitle()).toHaveTextContent(second.title);
      });

      it("unfolds «Создать» for the panel when the line of an old chat is pressed with it folded (С1б)", async () => {
        mockSummary();
        const { user } = await renderShell();
        await user.click(await within(leftPane()).findByRole("button", { name: second.title }));
        await user.click(screen.getByRole("button", { name: "Свернуть правую панель" }));

        await user.click(await within(screen.getByRole("main")).findByRole("button", { name: "Сводка 09.12, 10:41" }));

        expect(await screen.findByRole("dialog", { name: "Сводка" })).toBeInTheDocument();
      });

      it("shows the summary's file in the tree from the panel", async () => {
        mockSummary();
        const { user } = await renderShell();

        const panel = await openPanel(user);
        await user.click(within(panel).getByRole("button", { name: "Показать в дереве" }));

        expect(within(leftPane()).getByRole("tab", { name: "Файлы" })).toHaveAttribute("aria-selected", "true");
        const outside = await within(leftPane()).findByRole("group", { name: "Вне знаний" });
        await waitFor(() => expect(within(outside).getByRole("treeitem", { name: SUMMARY_FILE })).toHaveFocus());
      });
    });

    it("marks the open chat's summary «файл удалён» once the feed deletes its file", async () => {
      const SUMMARY_FILE = "docs/summaries/2026-12-09-1041.md";
      let deleted = false;
      mockWindow({
        discussion: () => ({
          remarks: [
            {
              kind: "summary",
              text: "Всё сделано.",
              citations: [],
              at: "2026-12-09T10:41:00+02:00",
              file: SUMMARY_FILE,
              ...(deleted ? { file_deleted: true } : {}),
            },
          ],
        }),
        project_feed: () =>
          deleted
            ? []
            : [{ kind: "summary", path: SUMMARY_FILE, at: "2026-12-09T10:41:00+02:00", chat: FIRST_CHAT.id, deletable: true }],
        delete_feed_item: () => {
          deleted = true;
          return null;
        },
      });
      const { user } = await renderShell();
      const chat = within(screen.getByRole("main"));
      expect(await chat.findByRole("button", { name: "Сводка 09.12, 10:41" })).toBeInTheDocument();

      await deleteFromFeed(user, /^Открыть: Сводка/);

      expect(await chat.findByText("Сводка 09.12, 10:41 · файл удалён")).toBeInTheDocument();
      expect(chat.queryByRole("button", { name: "Сводка 09.12, 10:41" })).not.toBeInTheDocument();
    });

    it("reads the open chat again once the feed renames its summary, so its line opens the new file", async () => {
      const SUMMARY_FILE = "docs/summaries/2026-12-09-1041.md";
      const RENAMED = "docs/summaries/Итоги.md";
      let renamed = false;
      const file = () => (renamed ? RENAMED : SUMMARY_FILE);
      const calls = mockWindow({
        open_created: ({ path }) => ({ path, kind: "report", page: null, before: "Всё сделано.", marked: null, after: "" }),
        discussion: () => ({
          remarks: [{ kind: "summary", text: "Всё сделано.", citations: [], at: "2026-12-09T10:41:00+02:00", file: file() }],
        }),
        project_feed: () => [{ kind: "summary", path: file(), at: "2026-12-09T10:41:00+02:00", chat: FIRST_CHAT.id, deletable: true }],
        rename_feed_item: () => {
          renamed = true;
          return RENAMED;
        },
      });
      const { user } = await renderShell();
      const chat = within(screen.getByRole("main"));
      await chat.findByRole("button", { name: "Сводка 09.12, 10:41" });
      const reads = callsOf(calls, "discussion").length;

      await renameInFeed(user, /^Открыть: Сводка/, "Итоги");
      await waitFor(() => expect(callsOf(calls, "discussion").length).toBeGreaterThan(reads));
      await user.click(chat.getByRole("button", { name: "Сводка 09.12, 10:41" }));

      await waitFor(() => expect(callsOf(calls, "open_created")).toEqual([{ root: PROJECT, kind: "summary", path: RENAMED }]));
    });

    it.each([
      ["Сводка", "summary", "summarize_project"],
      ["Сверка", "analysis", "analyze"],
    ] as const)("runs «%s» on the right alone: the open chat stays as it was through the run, its stop and its end (С1, С1а)", async (name, kind, command) => {
      let refuse: (error: CommandError) => void = () => {};
      const calls = mockWindow({
        discussion: () => KEPT,
        [command]: () => new Promise((_, reject) => (refuse = reject)),
        cancel_creation: () => {
          refuse({ kind: "cancelled", message: "Создание отменено" });
          return null;
        },
      });
      const { user } = await renderShell();
      const chat = screen.getByRole("region", { name: "Чат с блокнотом" });
      await within(chat).findByText("Так решил автор.");
      const before = chat.querySelector(".chat-scroll")!.innerHTML;

      await user.click(within(rightPane()).getByRole("button", { name }));
      const stop = await within(rightPane()).findByRole("button", { name: new RegExp(`^Остановить создание: ${name}`) });
      expect(chat.querySelector(".chat-scroll")!.innerHTML).toBe(before);
      await user.click(stop);

      await waitFor(() => expect(callsOf(calls, "cancel_creation")).toEqual([{ root: PROJECT, kind }]));
      const notice = await within(rightPane()).findByRole("group", { name: `Итог запуска: ${name}` });
      expect(notice).toHaveTextContent(`${name}: создание отменено, блокнот остановлен`);
      expect(screen.getByRole("main")).not.toHaveTextContent(/создание отменено/i);
      expect(chat.querySelector(".chat-scroll")!.innerHTML).toBe(before);

      await user.click(within(notice).getByRole("button", { name: "Запустить снова" }));
      await waitFor(() => expect(callsOf(calls, command)).toHaveLength(2));
      expect(within(rightPane()).queryByRole("group", { name: `Итог запуска: ${name}` })).not.toBeInTheDocument();
    });

    it("unfolds «Создать» to tell why a summary started from the rail failed (С1а)", async () => {
      mockWindow({
        summarize_project: () => {
          throw { kind: "provider", message: "Блокнот недоступен" } satisfies CommandError;
        },
      });
      const { user } = await renderShell();
      await user.click(screen.getByRole("button", { name: "Свернуть правую панель" }));

      await user.click(within(rightPane()).getByRole("button", { name: "Сводка" }));

      expect(await within(rightPane()).findByRole("alert")).toHaveTextContent("Блокнот недоступен");
    });

    it("unfolds «Создать» to tell why a podcast started from the rail failed", async () => {
      mockWindow({
        podcast: () => {
          throw { kind: "provider", message: "Блокнот недоступен" } satisfies CommandError;
        },
      });
      const { user } = await renderShell();
      await user.click(screen.getByRole("button", { name: "Свернуть правую панель" }));

      await user.click(within(rightPane()).getByRole("button", { name: "Подкаст" }));

      expect(await within(rightPane()).findByRole("alert")).toHaveTextContent("Блокнот недоступен");
    });

    it("holds the summary and the analysis while a question of the chat waits, and the question while they run", async () => {
      let answer: (value: unknown) => void = () => {};
      mockWindow({ ask_in_discussion: () => new Promise((resolve) => (answer = resolve)), summarize_project: () => new Promise(() => {}) });
      const { user } = await renderShell();
      const action = (name: string) => within(rightPane()).getByRole("button", { name });

      await user.type(screen.getByLabelText("Вопрос"), "Что нового?");
      await user.click(screen.getByRole("button", { name: "Спросить" }));
      await waitFor(() => expect(action("Сводка")).toBeDisabled());
      expect(action("Сверка")).toBeDisabled();

      await act(async () => answer({ answer: "Ничего.", citations: [] }));
      await waitFor(() => expect(action("Сводка")).toBeEnabled());
      await user.click(action("Сводка"));
      await user.type(screen.getByLabelText("Вопрос"), "А теперь?");
      expect(screen.getByRole("button", { name: "Спросить" })).toBeDisabled();
    });

    it("keeps a running summary's card and its stop in the feed after another chat is opened (091, С1)", async () => {
      const second: ChatEntry = { ...FIRST_CHAT, id: "2", title: "Про сводки" };
      let running: string[] = [];
      let refuse: (error: CommandError) => void = () => {};
      const calls = mockWindow({
        chats: () => [FIRST_CHAT, second],
        summarize_project: () => {
          running = ["summary"];
          return new Promise((_, reject) => (refuse = reject));
        },
        creations_running: () => running,
        cancel_creation: () => {
          running = [];
          refuse({ kind: "cancelled", message: "Создание отменено" });
          return null;
        },
      });
      const { user } = await renderShell();

      await user.click(within(rightPane()).getByRole("button", { name: "Сводка" }));
      expect(await within(rightPane()).findByRole("button", { name: /^Остановить создание: Сводка, идёт/ })).toBeInTheDocument();
      await user.click(await within(leftPane()).findByRole("button", { name: second.title }));
      expect(await screen.findByRole("heading", { level: 1, name: second.title })).toBeInTheDocument();

      const stop = within(rightPane()).getByRole("button", { name: /^Остановить создание: Сводка, идёт/ });
      await user.click(stop);

      await waitFor(() => expect(callsOf(calls, "cancel_creation")).toEqual([{ root: PROJECT, kind: "summary" }]));
      expect(
        await within(rightPane()).findByText("Сводка: создание отменено, блокнот остановлен"),
      ).toBeInTheDocument();
    });

    it("words a stopped media's notice by what it left in the notebook", async () => {
      let refuse: (error: CommandError) => void = () => {};
      mockWindow({
        podcast: () => new Promise((_, reject) => (refuse = reject)),
        media_generating: () => null,
        cancel_creation: () => {
          refuse({ kind: "cancelled", message: "Создание отменено, подкаст остался в блокноте" });
          return null;
        },
      });
      const { user } = await renderShell();

      await user.click(within(rightPane()).getByRole("button", { name: "Подкаст" }));
      await user.click(await within(rightPane()).findByRole("button", { name: /^Остановить создание: Подкаст/ }));

      expect(
        await within(screen.getByRole("main")).findByText("Подкаст: создание отменено, подкаст остался в блокноте"),
      ).toBeInTheDocument();
    });

    it("has neither a sync button nor a folder field nor consent boxes", async () => {
      mockWindow();
      await renderShell();

      expect(screen.queryByRole("button", { name: /Синхронизировать/ })).not.toBeInTheDocument();
      expect(screen.queryByRole("textbox", { name: "Папка проекта" })).not.toBeInTheDocument();
      expect(screen.queryByRole("checkbox")).not.toBeInTheDocument();
    });

    it("shows the project's chats under «Чаты» and the project's files under «Файлы»", async () => {
      mockWindow();
      const { user } = await renderShell();

      expect(within(leftPane()).getByRole("tab", { name: "Чаты" })).toHaveAttribute("aria-selected", "true");
      expect(await within(leftPane()).findByRole("region", { name: "Чаты проекта" })).toBeInTheDocument();
      expect(within(leftPane()).queryByRole("region", { name: "Файлы проекта" })).not.toBeInTheDocument();

      await user.click(within(leftPane()).getByRole("tab", { name: "Файлы" }));

      expect(within(leftPane()).getByRole("region", { name: "Файлы проекта" })).toBeInTheDocument();
      expect(within(leftPane()).queryByRole("region", { name: "Чаты проекта" })).not.toBeInTheDocument();
    });

    it("collapses either side into a rail and remembers it after the window reopens", async () => {
      mockWindow();
      const { user, unmount } = await renderShell();

      await user.click(screen.getByRole("button", { name: "Свернуть левую панель" }));
      await user.click(screen.getByRole("button", { name: "Свернуть правую панель" }));

      expect(within(leftPane()).queryByRole("tablist")).not.toBeInTheDocument();
      expect(within(rightPane()).queryByRole("region", { name: "Лента" })).not.toBeInTheDocument();
      unmount();
      await renderShell();
      expect(screen.getByRole("button", { name: "Развернуть левую панель" })).toBeInTheDocument();
      expect(screen.getByRole("button", { name: "Развернуть панель создания" })).toBeInTheDocument();

      await user.click(screen.getByRole("button", { name: "Развернуть левую панель" }));
      await user.click(screen.getByRole("button", { name: "Развернуть панель создания" }));

      expect(within(leftPane()).getByRole("tablist")).toBeInTheDocument();
      expect(within(rightPane()).getByRole("region", { name: "Лента" })).toBeInTheDocument();
    });

    describe("small windows", () => {
      const wide = window.innerWidth;
      const resize = (width: number) =>
        act(() => {
          window.innerWidth = width;
          window.dispatchEvent(new Event("resize"));
        });

      afterEach(() => {
        window.innerWidth = wide;
        localStorage.clear();
      });

      it("keeps an open file, its typed text and «Сверка» in sight when the panel they came from folds", async () => {
        const path = "src/discount.ts";
        const text = "const DISCOUNT = 0.15;\n";
        mockWindow({
          project_files: () => [{ name: "Код: src", kind: "code", files: [path], state: "in_notebook" }],
          open_file: () => ({ path, kind: "code", page: null, before: text, marked: null, after: "" }),
          document_source: () => ({ path, text, sha256: "sha" }),
          file_problems: ({ text }) => ({ text, problems: [], notes: [] }),
          project_feed: () => [{ kind: "report", path: "docs/mismatches/a.md", at: "2026-12-09T09:30:00+02:00", chat: null, deletable: true }],
          compare_report: (): ReportComparison => ({
            path: "docs/mismatches/a.md",
            report: { started_at: "2026-12-09T09:30:00+02:00", commit: null, pairs: [] },
            files: [],
            places_now: [],
            mismatches: [],
          }),
        });
        const { user } = await renderShell();
        await user.click(within(leftPane()).getByRole("tab", { name: "Файлы" }));
        await user.click(within(await within(leftPane()).findByRole("treeitem", { name: path })).getByRole("button"));
        const file = await screen.findByRole("dialog", { name: path });
        await waitFor(() => expect(editorRoot(file)).not.toBeNull());
        typeOver(file, "0.15", "0.10");

        resize(500);

        expect(within(leftPane()).queryByRole("tablist")).not.toBeInTheDocument();
        expect(screen.getByRole("dialog", { name: path })).toBeVisible();
        expect(textIn(file)).toBe("const DISCOUNT = 0.10;\n");
        await user.click(within(file).getByRole("button", { name: "Закрыть" }));
        await user.click(screen.getByRole("button", { name: "Не сохранять" }));

        resize(1300);
        await user.click(await within(rightPane()).findByRole("button", { name: /^Открыть: Сверка/ }));
        const report = await screen.findByRole("dialog", { name: "Сверка" });
        resize(900);
        expect(within(rightPane()).queryByRole("region", { name: "Лента" })).not.toBeInTheDocument();
        expect(report).toBeVisible();
        await user.keyboard("{Escape}");
        expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
      });

      it("folds «Создать» into its rail in a middle window and opens it over the chat, keeping the choice", async () => {
        mockWindow();
        const { user } = await renderShell();
        resize(900);

        expect(within(rightPane()).queryByRole("region", { name: "Лента" })).not.toBeInTheDocument();
        expect(within(leftPane()).getByRole("tablist")).toBeInTheDocument();
        await user.click(screen.getByRole("button", { name: "Развернуть панель создания" }));

        expect(within(rightPane()).getByRole("region", { name: "Лента" })).toBeInTheDocument();
        expect(rightPane()).toHaveClass("pane--over");
        await user.keyboard("{Escape}");
        expect(within(rightPane()).queryByRole("region", { name: "Лента" })).not.toBeInTheDocument();

        resize(1300);
        expect(within(rightPane()).getByRole("region", { name: "Лента" })).toBeInTheDocument();
        expect(rightPane()).not.toHaveClass("pane--over");
      });

      it("folds both sides in a narrow window and opens one at a time over the chat, closed by a click beside it", async () => {
        mockWindow();
        const { user } = await renderShell();
        resize(700);

        expect(within(leftPane()).queryByRole("tablist")).not.toBeInTheDocument();
        expect(within(rightPane()).queryByRole("region", { name: "Лента" })).not.toBeInTheDocument();
        await user.click(within(leftPane()).getByRole("button", { name: "Файлы проекта" }));
        expect(within(leftPane()).getByRole("region", { name: "Файлы проекта" })).toBeInTheDocument();
        expect(leftPane()).toHaveClass("pane--over");

        await user.click(screen.getByRole("button", { name: "Развернуть панель создания" }));
        expect(within(leftPane()).queryByRole("tablist")).not.toBeInTheDocument();
        expect(within(rightPane()).getByRole("region", { name: "Лента" })).toBeInTheDocument();

        fireEvent.mouseDown(screen.getByTestId("pane-scrim"));
        expect(within(rightPane()).queryByRole("region", { name: "Лента" })).not.toBeInTheDocument();
      });
    });

    describe("collapsed feed rail", () => {
      const feedRail = () => screen.getByRole("navigation", { name: "Свёрнутая панель создания" });

      async function renderCollapsedFeed() {
        const shown = await renderShell();
        await shown.user.click(screen.getByRole("button", { name: "Свернуть правую панель" }));
        return shown;
      }

      it("shows «Развернуть» and the six kinds in the row's order", async () => {
        mockWindow();
        await renderCollapsedFeed();

        await waitFor(() =>
          expect(within(feedRail()).getAllByRole("button").map((button) => button.getAttribute("aria-label"))).toEqual([
            "Развернуть панель создания",
            "Сводка",
            "Сверка",
            "Документ",
            "Инфографика",
            "Подкаст",
            "Видео",
          ]),
        );
      });

      it("starts a video from the rail with the feed kept folded and rings the video's icon", async () => {
        const calls = mockWindow({ video: () => new Promise(() => {}) });
        const { user } = await renderCollapsedFeed();

        const video = await within(feedRail()).findByRole("button", { name: "Видео" });
        await waitFor(() => expect(video).toBeEnabled());
        await user.click(video);

        await waitFor(() => expect(callsOf(calls, "video")).toEqual([{ root: PROJECT }]));
        expect(within(rightPane()).queryByRole("region", { name: "Лента" })).not.toBeInTheDocument();
        expect(within(feedRail()).getByRole("button", { name: "Видео" })).toHaveAttribute("aria-busy", "true");
        expect(within(feedRail()).getByRole("button", { name: "Подкаст" })).not.toHaveAttribute("aria-busy");
      });

      it("summarizes the project from the rail with the feed kept folded", async () => {
        const calls = mockWindow({ summarize_project: () => new Promise(() => {}) });
        const { user } = await renderCollapsedFeed();

        await user.click(within(feedRail()).getByRole("button", { name: "Сводка" }));

        await waitFor(() => expect(callsOf(calls, "summarize_project")).toEqual([{ root: PROJECT }]));
        expect(within(rightPane()).queryByRole("region", { name: "Лента" })).not.toBeInTheDocument();
        expect(within(feedRail()).getByRole("button", { name: "Сводка" })).toHaveAttribute("aria-busy", "true");
      });

      it("holds «Документ» on an empty chat with the row's hint", async () => {
        mockWindow();
        await renderCollapsedFeed();

        const draft = within(feedRail()).getByRole("button", { name: "Документ" });
        expect(draft).toBeDisabled();
        expect(draft).toHaveAttribute("title", "Документ. Оформлять не из чего: чат пуст.");
      });

      it("holds the rail's kinds while the project refused the notebook, as the open feed is held, but still expands", async () => {
        mockWindow({ get_settings: () => REAL_SETTINGS, get_consent: () => REFUSED });
        const user = userEvent.setup();
        render(<Shell />);
        await screen.findByRole("button", { name: "Знания не отправляются — разрешить" });
        await user.click(screen.getByRole("button", { name: "Свернуть правую панель" }));

        expect(within(feedRail()).getByRole("button", { name: "Видео" }).closest("[inert]")).not.toBeNull();
        expect(within(feedRail()).getByRole("button", { name: "Сводка" }).closest("[inert]")).not.toBeNull();
        expect(within(feedRail()).getByRole("button", { name: "Развернуть панель создания" }).closest("[inert]")).toBeNull();
      });

      it("shows the media held on a provider that makes none, though the row leaves them out", async () => {
        mockWindow({ media_supported: () => false });
        const { user } = await renderCollapsedFeed();

        const video = within(feedRail()).getByRole("button", { name: "Видео" });
        expect(video).toBeDisabled();
        expect(video).toHaveAttribute("title", "Видео. Этот провайдер не создаёт медиа.");
        await user.click(within(feedRail()).getByRole("button", { name: "Развернуть панель создания" }));
        const feed = within(rightPane()).getByRole("region", { name: "Лента" });
        expect(within(feed).getByRole("button", { name: "Сводка" })).toBeInTheDocument();
        expect(within(feed).queryByRole("button", { name: "Видео" })).not.toBeInTheDocument();
      });
    });

    it("opens the files from the collapsed rail", async () => {
      mockWindow();
      const { user } = await renderShell();
      await user.click(screen.getByRole("button", { name: "Свернуть левую панель" }));

      await user.click(within(leftPane()).getByRole("button", { name: "Файлы проекта" }));

      expect(within(leftPane()).getByRole("region", { name: "Файлы проекта" })).toBeInTheDocument();
    });
  });

  describe("login at startup", () => {
    const EXPIRED = {
      get_settings: () => REAL_SETTINGS,
      check_login: () => ({ state: "expired" }),
      restore_login: () => ({ state: "google_signed_out" }),
    };

    it("checks the notebook login before it opens the project", async () => {
      const calls = mockWindow({ get_settings: () => REAL_SETTINGS });
      await renderShell();

      const cmds = calls.map((call) => call.cmd);
      expect(cmds.indexOf("check_login")).toBeGreaterThanOrEqual(0);
      expect(cmds.indexOf("check_login")).toBeLessThan(cmds.indexOf("open_project"));
    });

    it("asks nothing of the login with the fake provider", async () => {
      const calls = mockWindow();
      await renderShell();

      expect(callsOf(calls, "check_login")).toEqual([]);
    });

    it("going on without the notebook neither syncs nor hides that the login expired", async () => {
      const calls = mockWindow(EXPIRED);
      const user = userEvent.setup();
      render(<Shell />);

      await user.click(await screen.findByRole("button", { name: "Продолжить без блокнота" }));

      expect(await screen.findByRole("button", { name: "Знания не обновляются — вход истёк" })).toBeInTheDocument();
      expect(within(leftPane()).getByText("вход истёк")).toBeInTheDocument();
      expect(callsOf(calls, "open_project")).toEqual([]);
    });

    it("keeps the own folder for the next start even without the notebook", async () => {
      const calls = mockWindow(EXPIRED);
      const user = userEvent.setup();
      render(<Shell />);

      await user.click(await screen.findByRole("button", { name: "Продолжить без блокнота" }));

      await waitFor(() => expect(callsOf(calls, "remember_project")).toEqual([{ root: PROJECT }]));
      expect(callsOf(calls, "open_project")).toEqual([]);
    });

    it("without notebooklm, going on asks for a login and leads to the notebook settings", async () => {
      const calls = mockWindow({
        get_settings: () => REAL_SETTINGS,
        check_login: () => ({ state: "not_installed", reason: "программа notebooklm не найдена (notebooklm)" }),
      });
      const user = userEvent.setup();
      render(<Shell />);

      await user.click(await screen.findByRole("button", { name: "Продолжить без блокнота" }));

      expect(await within(leftPane()).findByText("нужен вход")).toBeInTheDocument();
      await user.click(screen.getByRole("button", { name: "Знания не обновляются — нужен вход" }));
      expect(screen.getByRole("dialog", { name: "Профиль и настройки" })).toBeInTheDocument();
      expect(callsOf(calls, "open_project")).toEqual([]);
    });

    it("shows the login over the window when the app needs a person, keeping the chat", async () => {
      let needed = false;
      mockWindow({ get_settings: () => REAL_SETTINGS, knowledge_status: () => ({ ...FRESH, login_needed: needed }) });
      const { user } = await renderShell();
      await user.type(screen.getByLabelText("Вопрос"), "Что такое пакет?");

      needed = true;

      expect(await screen.findByText("Вход в Gemini Notebook истёк", {}, { timeout: 5000 })).toBeInTheDocument();
      expect(screen.getByLabelText("Вопрос")).toHaveValue("Что такое пакет?");
    });

    it("going on without the notebook from the login over the window stops the knowledge", async () => {
      let needed = false;
      mockWindow({ get_settings: () => REAL_SETTINGS, knowledge_status: () => ({ ...FRESH, login_needed: needed }) });
      const { user } = await renderShell();
      needed = true;

      await user.click(await screen.findByRole("button", { name: "Продолжить без блокнота" }, { timeout: 5000 }));

      expect(await screen.findByRole("button", { name: "Знания не обновляются — вход истёк" })).toBeInTheDocument();
      expect(within(leftPane()).getByText("вход истёк")).toBeInTheDocument();
    });

    it("shows the login over the window once per need, not once per poll", async () => {
      const EXPIRED_TITLE = "Вход в Gemini Notebook истёк";
      let needed = false;
      const calls = mockWindow({
        get_settings: () => REAL_SETTINGS,
        log_in_notebook: () => ({ state: "not_needed" }),
        knowledge_status: () => ({ ...FRESH, login_needed: needed }),
      });
      const { user } = await renderShell();
      const polls = () => callsOf(calls, "knowledge_status").length;
      const pollsPass = async (count: number) => {
        const from = polls();
        await waitFor(() => expect(polls()).toBeGreaterThanOrEqual(from + count), { timeout: 5000 });
      };
      needed = true;
      await user.click(await screen.findByRole("button", { name: "Войти в браузере" }, { timeout: 5000 }));
      await waitFor(() => expect(screen.queryByText(EXPIRED_TITLE)).not.toBeInTheDocument());

      await pollsPass(2);
      expect(screen.queryByText(EXPIRED_TITLE)).not.toBeInTheDocument();

      needed = false;
      await pollsPass(1);
      needed = true;
      expect(await screen.findByText(EXPIRED_TITLE, {}, { timeout: 5000 })).toBeInTheDocument();
    }, 20000);

    it("a question refused for the login leaves no error in the chat, only the login over it", async () => {
      mockWindow({
        get_settings: () => REAL_SETTINGS,
        ask_in_discussion: () => {
          const error: CommandError = { kind: "login_required", message: "вход в Gemini Notebook истёк или не выполнен" };
          throw error;
        },
      });
      const { user } = await renderShell();
      await user.type(screen.getByLabelText("Вопрос"), "Что такое пакет?");
      await user.click(screen.getByRole("button", { name: "Спросить" }));

      expect(await screen.findByText("Вход в Gemini Notebook истёк")).toBeInTheDocument();
      expect(screen.queryByText(/вход в Gemini Notebook истёк или не выполнен/)).not.toBeInTheDocument();
      expect(screen.getByLabelText("Вопрос")).toHaveValue("Что такое пакет?");
    });

    it("a question refused for the login waits in the box and goes again after the login", async () => {
      let asked = 0;
      const calls = mockWindow({
        get_settings: () => REAL_SETTINGS,
        log_in_notebook: () => ({ state: "done" }),
        ask_in_discussion: () => {
          asked += 1;
          if (asked === 1) {
            const error: CommandError = { kind: "login_required", message: "вход в Gemini Notebook истёк" };
            throw error;
          }
          return { answer: "Пакет — единица знаний", citations: [] };
        },
      });
      const { user } = await renderShell();
      await user.type(screen.getByLabelText("Вопрос"), "Что такое пакет?");
      await user.click(screen.getByRole("button", { name: "Спросить" }));

      expect(await screen.findByText("Вход в Gemini Notebook истёк")).toBeInTheDocument();
      expect(screen.getByLabelText("Вопрос")).toHaveValue("Что такое пакет?");
      await user.click(screen.getByRole("button", { name: "Войти в браузере" }));

      await waitFor(() => expect(callsOf(calls, "ask_in_discussion")).toHaveLength(2));
      const [first, second] = callsOf(calls, "ask_in_discussion") as { question: string }[];
      expect(second.question).toBe(first.question);
      await waitFor(() => expect(screen.queryByText("Вход в Gemini Notebook истёк")).not.toBeInTheDocument());
    });

    it("the header leads back to the login, and a login there opens the project", async () => {
      const calls = mockWindow({ ...EXPIRED, log_in_notebook: () => ({ state: "done" }) });
      const user = userEvent.setup();
      render(<Shell />);
      await user.click(await screen.findByRole("button", { name: "Продолжить без блокнота" }));

      await user.click(await screen.findByRole("button", { name: "Знания не обновляются — вход истёк" }));
      expect(await screen.findByText("Вход в Gemini Notebook истёк")).toBeInTheDocument();
      await user.click(screen.getByRole("button", { name: "Войти в браузере" }));

      await waitFor(() => expect(callsOf(calls, "open_project")).toEqual([{ root: PROJECT }]));
      expect(await within(leftPane()).findByText("аккаунты подключены")).toBeInTheDocument();
    });
  });

  describe("knowledge", () => {
    it("opens the default project once settings are known and polls its knowledge, never syncing itself", async () => {
      const calls = mockWindow();
      await renderShell();

      expect(callsOf(calls, "open_project")).toEqual([{ root: PROJECT }]);
      await waitFor(() => expect(callsOf(calls, "knowledge_status")).toContainEqual({ root: PROJECT }), { timeout: 2500 });
      const cmds = calls.map((call) => call.cmd);
      expect(cmds).not.toContain("sync");
      expect(cmds).not.toContain("notebook_freshness");
      expect(cmds).not.toContain("last_background_sync");
    });

    it("lets a question go while knowledge is being updated, but holds the analysis", async () => {
      const syncing: KnowledgeStatus = { state: "syncing", summary: null, error: null, finished_at: null };
      mockWindow({ open_project: () => syncing, knowledge_status: () => syncing });
      const user = userEvent.setup();
      render(<Shell />);

      expect(await screen.findByRole("button", { name: "Обновляю знания…" })).toBeInTheDocument();
      await user.type(await screen.findByLabelText("Вопрос"), "Что такое пакет?");
      expect(screen.getByRole("button", { name: "Спросить" })).toBeEnabled();
      expect(screen.getByRole("button", { name: "Сверка" })).toBeDisabled();
    });

    it("asks for the project's files again once a sync finishes", async () => {
      let finished = FRESH.finished_at;
      const calls = mockWindow({ knowledge_status: () => ({ ...FRESH, finished_at: finished }) });
      const { user } = await renderShell();
      await user.click(within(leftPane()).getByRole("tab", { name: "Файлы" }));
      await waitFor(() => expect(callsOf(calls, "project_files").length).toBeGreaterThan(0));
      const before = callsOf(calls, "project_files").length;

      finished = "2026-12-09T10:45:00+02:00";

      await waitFor(() => expect(callsOf(calls, "project_files").length).toBeGreaterThan(before), { timeout: 3000 });
    });

    it("captions chat questions with the project folder and the provider in use", async () => {
      mockWindow();
      const { user } = await renderShell();

      await user.type(screen.getByLabelText("Вопрос"), "Что такое пакет?");
      await user.click(screen.getByRole("button", { name: "Спросить" }));

      expect(await screen.findByText("LivingDocs · Фейковый")).toBeInTheDocument();
    });
  });

  describe("chats", () => {
    const chat = (id: string, title: string, last_at = "2026-12-09T10:00:00+02:00", archived = false): ChatEntry => ({
      id,
      title,
      created_at: last_at,
      last_at,
      archived,
    });
    const RUST = chat("7", "Почему ядро на Rust?");
    const MANIFEST = chat("8", "Что такое манифест?", "2026-12-08T10:00:00+02:00");
    const remarksOf = (question: string, answer: string): Discussion => ({
      remarks: [
        { kind: "question", text: question, citations: [], at: "2026-12-09T10:00:00+02:00" },
        { kind: "answer", text: answer, citations: [], at: "2026-12-09T10:00:05+02:00" },
      ],
    });
    const history: Record<string, Discussion> = {
      "7": remarksOf("Почему ядро на Rust?", "Так решил автор."),
      "8": remarksOf("Что такое манифест?", "Манифест — запись пакетов."),
    };
    const centerTitle = () => screen.getByRole("heading", { level: 1 });

    it("creates the first chat of a project with none and opens it", async () => {
      const calls = mockWindow({ chats: () => [], create_chat: () => chat("1", "Новый чат") });
      render(<Shell />);

      expect(await screen.findByRole("heading", { level: 1, name: "Новый чат" })).toBeInTheDocument();
      expect(callsOf(calls, "create_chat")).toEqual([{ root: PROJECT }]);
      await screen.findByLabelText("Вопрос");
      expect(callsOf(calls, "discussion")).toEqual([{ root: PROJECT, chat: "1" }]);
    });

    it("opens the newest active chat and names the middle after it", async () => {
      const calls = mockWindow({ chats: ({ archived }) => (archived ? [] : [RUST, MANIFEST]), discussion: ({ chat: id }) => history[id as string] });
      render(<Shell />);

      expect(await screen.findByText("Так решил автор.")).toBeInTheDocument();
      expect(centerTitle()).toHaveTextContent("Почему ядро на Rust?");
      expect(callsOf(calls, "create_chat")).toEqual([]);
      expect(await within(leftPane()).findByRole("button", { name: "Почему ядро на Rust?" })).toHaveAttribute("aria-current", "true");
    });

    it("opens the newest archived chat rather than a new one when no chat is active", async () => {
      const archived = chat("5", "Старый разговор", "2026-11-01T10:00:00+02:00", true);
      const calls = mockWindow({ chats: ({ archived: wanted }) => (wanted ? [archived] : []), discussion: () => remarksOf("Старый вопрос", "Старый ответ") });
      render(<Shell />);

      expect(await screen.findByText("Старый ответ")).toBeInTheDocument();
      expect(callsOf(calls, "create_chat")).toEqual([]);
      expect(callsOf(calls, "discussion")).toEqual([{ root: PROJECT, chat: "5" }]);
    });

    it("keeps the archive in the project settings and puts a returned chat back into the list on the left", async () => {
      let archived = [chat("5", "Старый разговор", "2026-11-01T10:00:00+02:00", true)];
      let active = [RUST];
      const calls = mockWindow({
        chats: ({ archived: wanted }) => (wanted ? archived : active),
        archive_chat: () => {
          active = [...active, { ...archived[0], archived: false }];
          archived = [];
          return null;
        },
        discussion: ({ chat: id }) => history[id as string] ?? remarksOf("Вопрос", "Ответ"),
      });
      const user = userEvent.setup();
      render(<Shell />);
      await screen.findByText("Так решил автор.");
      expect(within(leftPane()).queryByRole("button", { name: "Старый разговор" })).not.toBeInTheDocument();
      expect(within(leftPane()).queryByRole("radio", { name: "Архив" })).not.toBeInTheDocument();

      const settings = await openSettings(user);
      await user.click(within(settings).getByRole("tab", { name: "Архив чатов" }));
      await user.click(await within(settings).findByRole("button", { name: "Вернуть «Старый разговор»" }));

      expect(await within(leftPane()).findByRole("button", { name: "Старый разговор" })).toBeInTheDocument();
      expect(callsOf(calls, "archive_chat")).toEqual([{ root: PROJECT, chat: "5", archived: false }]);
    });

    it("shows the history of the chat picked in the list, not of the one before", async () => {
      const calls = mockWindow({ chats: ({ archived }) => (archived ? [] : [RUST, MANIFEST]), discussion: ({ chat: id }) => history[id as string] });
      const user = userEvent.setup();
      render(<Shell />);
      await screen.findByText("Так решил автор.");

      await user.click(await within(leftPane()).findByRole("button", { name: "Что такое манифест?" }));

      expect(await screen.findByText("Манифест — запись пакетов.")).toBeInTheDocument();
      expect(screen.queryByText("Так решил автор.")).not.toBeInTheDocument();
      expect(centerTitle()).toHaveTextContent("Что такое манифест?");
      expect(callsOf(calls, "discussion")).toEqual([
        { root: PROJECT, chat: "7" },
        { root: PROJECT, chat: "8" },
      ]);
    });

    describe("after the window is reloaded", () => {
      /** The window reloaded: all it held is gone, what it kept in `sessionStorage` stays. */
      const reload = () => {
        cleanup();
        return render(<Shell />);
      };

      async function openManifest(handlers: Parameters<typeof mockWindow>[0] = {}) {
        const calls = mockWindow({
          chats: ({ archived }) => (archived ? [] : [RUST, MANIFEST]),
          discussion: ({ chat: id }) => history[id as string],
          ...handlers,
        });
        const user = userEvent.setup();
        render(<Shell />);
        await screen.findByText("Так решил автор.");
        await user.click(await within(leftPane()).findByRole("button", { name: "Что такое манифест?" }));
        await screen.findByText("Манифест — запись пакетов.");
        return { calls, user };
      }

      it("opens the chat that was open, not the newest one", async () => {
        const { calls } = await openManifest();
        const before = callsOf(calls, "discussion").length;

        reload();

        expect(await screen.findByText("Манифест — запись пакетов.")).toBeInTheDocument();
        expect(centerTitle()).toHaveTextContent("Что такое манифест?");
        expect(callsOf(calls, "discussion").slice(before)).toEqual([{ root: PROJECT, chat: "8" }]);
      });

      it("opens it from the archive too", async () => {
        let archivedNow = false;
        await openManifest({
          chats: ({ archived }) => {
            if (!archivedNow) return archived ? [] : [RUST, MANIFEST];
            return archived ? [{ ...MANIFEST, archived: true }] : [RUST];
          },
        });
        archivedNow = true;

        reload();

        expect(await screen.findByText("Манифест — запись пакетов.")).toBeInTheDocument();
      });

      it("opens the newest one once the open one is gone", async () => {
        let chats = [RUST, MANIFEST];
        await openManifest({ chats: ({ archived }) => (archived ? [] : chats) });
        chats = [RUST];

        reload();

        expect(await screen.findByText("Так решил автор.")).toBeInTheDocument();
      });

      it("keeps to the project: another one opens its newest chat, whatever its ids", async () => {
        let project = PROJECT;
        const { calls } = await openManifest({ open_test_project: () => project });
        project = "D:\\Other";

        reload();

        await waitFor(() => expect(callsOf(calls, "discussion")).toContainEqual({ root: "D:\\Other", chat: "7" }));
        expect(callsOf(calls, "discussion")).not.toContainEqual({ root: "D:\\Other", chat: "8" });
      });

      it("keeps to the mode: the other one opens its newest chat", async () => {
        let settings = FAKE_SETTINGS;
        await openManifest({ get_settings: () => settings });
        settings = REAL_SETTINGS;

        reload();

        expect(await screen.findByText("Так решил автор.")).toBeInTheDocument();
      });

      it("opens it once: the project opened anew later shows its newest chat", async () => {
        const { user } = await openManifest();
        reload();
        await screen.findByText("Манифест — запись пакетов.");

        const settings = await openSettings(user);
        await user.click(within(settings).getByRole("tab", { name: "Папка" }));
        await user.click(within(settings).getByRole("button", { name: "Сбросить тестовый проект" }));
        await user.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Сбросить" }));

        expect(await screen.findByText("Так решил автор.")).toBeInTheDocument();
      });
    });

    it("opens the next active chat once the open one is deleted", async () => {
      let chats = [RUST, MANIFEST];
      const calls = mockWindow({
        chats: ({ archived }) => (archived ? [] : chats),
        delete_chat: ({ chat: id }) => {
          chats = chats.filter((entry) => entry.id !== id);
          return null;
        },
        discussion: ({ chat: id }) => history[id as string],
      });
      const user = userEvent.setup();
      render(<Shell />);
      await screen.findByText("Так решил автор.");

      await user.click((await within(leftPane()).findAllByRole("button", { name: "Действия с чатом" }))[0]);
      await user.click(screen.getByRole("menuitem", { name: "Удалить" }));
      await user.click(within(screen.getByRole("alertdialog", { name: "Вы точно уверены?" })).getByRole("button", { name: "Удалить" }));

      expect(await screen.findByText("Манифест — запись пакетов.")).toBeInTheDocument();
      expect(callsOf(calls, "delete_chat")).toEqual([{ root: PROJECT, chat: "7" }]);
      expect(centerTitle()).toHaveTextContent("Что такое манифест?");
    });

    it("starts a new chat once the only one is deleted", async () => {
      let chats = [RUST];
      const calls = mockWindow({
        chats: ({ archived }) => (archived ? [] : chats),
        delete_chat: () => {
          chats = [];
          return null;
        },
        create_chat: () => {
          chats = [chat("9", "Новый чат")];
          return chats[0];
        },
      });
      const user = userEvent.setup();
      render(<Shell />);
      await screen.findByRole("heading", { level: 1, name: "Почему ядро на Rust?" });

      await user.click(await within(leftPane()).findByRole("button", { name: "Действия с чатом" }));
      await user.click(screen.getByRole("menuitem", { name: "Удалить" }));
      await user.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Удалить" }));

      expect(await screen.findByRole("heading", { level: 1, name: "Новый чат" })).toBeInTheDocument();
      expect(callsOf(calls, "create_chat")).toEqual([{ root: PROJECT }]);
    });

    it("reads the list again after an answer, so the chat takes the name of its first question", async () => {
      let asked = false;
      mockWindow({
        chats: ({ archived }) => (archived ? [] : [asked ? chat("1", "Что такое пакет?") : chat("1", "Новый чат")]),
        ask_in_discussion: () => {
          asked = true;
          return { answer: "Пакет — набор файлов.", citations: [] };
        },
      });
      const { user } = await renderShell();

      await user.type(screen.getByLabelText("Вопрос"), "Что такое пакет?");
      await user.click(screen.getByRole("button", { name: "Спросить" }));

      expect(await screen.findByRole("heading", { level: 1, name: "Что такое пакет?" })).toBeInTheDocument();
      expect(await within(leftPane()).findByRole("button", { name: "Что такое пакет?" })).toBeInTheDocument();
    });

    it("gives the chat the name of a task whose edits were stopped", async () => {
      let kept = false;
      mockWindow({
        chats: ({ archived }) => (archived ? [] : [kept ? chat("1", "Обнови README") : chat("1", "Новый чат")]),
        propose_task_edits: () => {
          kept = true;
          throw { kind: "edit_model", message: "Прогон модели правок отменён" };
        },
      });
      const { user } = await renderShell();

      await user.click(screen.getByRole("button", { name: "Предложить правки…" }));
      await user.type(screen.getByRole("textbox", { name: "Что изменить в проекте?" }), "Обнови README");
      await user.click(screen.getByRole("button", { name: "Предложить правки" }));

      expect(await screen.findByText("Прогон модели правок отменён")).toBeInTheDocument();
      expect(await screen.findByRole("heading", { level: 1, name: "Обнови README" })).toBeInTheDocument();
      expect(await within(leftPane()).findByRole("button", { name: "Обнови README" })).toBeInTheDocument();
    });

    it("opens the file of a chip over the chat, leaves the left pane on «Чаты» and numbers the file in the tree", async () => {
      const path = "crates/livingdocs-core/src/sync.rs";
      mockWindow({
        project_files: () => [{ name: "Код: crates", kind: "code", files: [path, "src/App.tsx"], state: "in_notebook" }],
        ask_in_discussion: () => ({
          answer: "Синхронизация описана в коде [1].",
          citations: [{ number: 1, package: "Код: crates", kind: "code", commit: null, built_at: null, cited_text: "fn sync()", page: null }],
          sources: [{ number: 1, path, package: "Код: crates", kind: "code", lines: [{ from: 1, to: 9 }], footnotes: [1] }],
        }),
        open_place: () => ({ path, kind: "code", page: null, before: "", marked: "fn sync()", after: "" }),
        file_problems: () => ({ text: "", problems: [], notes: [] }),
      });
      const { user } = await renderShell();
      await user.type(screen.getByLabelText("Вопрос"), "Как синхронизируется проект?");
      await user.click(screen.getByRole("button", { name: "Спросить" }));

      await user.click(await screen.findByRole("button", { name: "1 sync.rs код" }));

      expect(await screen.findByRole("dialog", { name: path })).toBeInTheDocument();
      expect(within(leftPane()).getByRole("tab", { name: "Чаты" })).toHaveAttribute("aria-selected", "true");
      await user.keyboard("{Escape}");
      await user.click(within(leftPane()).getByRole("tab", { name: "Файлы" }));
      const item = await within(leftPane()).findByRole("treeitem", { name: path });
      expect(within(item).getByLabelText("Источник 1")).toHaveTextContent("1");
    });

    it("lights the files of the selected answer, and none when the chat has no answer", async () => {
      const path = "src/App.tsx";
      mockWindow({
        project_files: () => [{ name: "Код: src", kind: "code", files: [path], state: "in_notebook" }],
        discussion: () => ({
          remarks: [
            { kind: "question", text: "Что в App?", citations: [], at: "2026-12-09T10:00:00+02:00" },
            {
              kind: "answer",
              text: "Корень окна [1].",
              citations: [],
              at: "2026-12-09T10:00:05+02:00",
              sources: [{ number: 1, path, package: "Код: src", kind: "code", lines: [], footnotes: [1] }],
            },
          ],
        }),
      });
      const { user } = await renderShell();
      await screen.findByText("Корень окна [1].");

      await user.click(within(leftPane()).getByRole("tab", { name: "Файлы" }));

      expect(await within(await within(leftPane()).findByRole("treeitem", { name: path })).findByLabelText("Источник 1")).toBeInTheDocument();
      expect(within(leftPane()).getByRole("radio", { name: "В ответе 1" })).toBeInTheDocument();
    });
    it("picks a chat again from the test mode's store when the mode changes", async () => {
      let mode: Mode = "normal";
      const calls = mockWindow({
        get_settings: () => REAL_SETTINGS,
        save_settings: ({ settings }) => {
          mode = (settings as Settings).mode;
          return null;
        },
        chats: ({ archived }) => (archived ? [] : [mode === "test" ? chat("1", "Чат фейка") : chat("5", "Чат блокнота")]),
        discussion: ({ chat: id }) => remarksOf(id === "5" ? "Вопрос блокнота" : "Вопрос фейка", "Ответ"),
      });
      const { user } = await renderShell();
      expect(centerTitle()).toHaveTextContent("Чат блокнота");
      const settings = await openSettings(user);
      await user.click(within(settings).getByRole("tab", { name: "Режим" }));

      await user.click(within(settings).getByRole("radio", { name: /Тестовый/ }));

      expect(await screen.findByRole("heading", { level: 1, name: "Чат фейка" })).toBeInTheDocument();
      await screen.findByText("Вопрос фейка");
      const reads = callsOf(calls, "discussion");
      expect(reads[reads.length - 1]).toEqual({ root: PROJECT, chat: "1" });
    });

    it("gives no badge in a project's tree to the sources of another project's answer", async () => {
      const path = "src/App.tsx";
      mockWindow({
        get_settings: () => REAL_SETTINGS,
        "plugin:dialog|open": () => "D:\\Other",
        chats: ({ root, archived }) => (root !== PROJECT ? new Promise(() => {}) : archived ? [] : [RUST]),
        project_files: () => [{ name: "Код: src", kind: "code", files: [path], state: "in_notebook" }],
        discussion: () => ({
          remarks: [
            { kind: "question", text: "Что в App?", citations: [], at: "2026-12-09T10:00:00+02:00" },
            {
              kind: "answer",
              text: "Корень окна [1].",
              citations: [],
              at: "2026-12-09T10:00:05+02:00",
              sources: [{ number: 1, path, package: "Код: src", kind: "code", lines: [], footnotes: [1] }],
            },
          ],
        }),
      });
      const { user } = await renderShell();
      await screen.findByText("Корень окна [1].");
      await user.click(within(leftPane()).getByRole("tab", { name: "Файлы" }));
      expect(await within(await within(leftPane()).findByRole("treeitem", { name: path })).findByLabelText("Источник 1")).toBeInTheDocument();
      const settings = await openSettings(user);
      await user.click(within(settings).getByRole("tab", { name: "Папка" }));

      await user.click(within(settings).getByRole("button", { name: "Открыть другую папку…" }));

      const other = await within(leftPane()).findByRole("treeitem", { name: path });
      expect(within(other).queryByLabelText(/Источник/)).not.toBeInTheDocument();
    });

    it("shows an answer that came after the chat was left and opened again", async () => {
      let saved = false;
      let release: () => void = () => {};
      mockWindow({
        chats: ({ archived }) => (archived ? [] : [RUST, MANIFEST]),
        discussion: ({ chat: id }) => (id === "7" && saved ? remarksOf("Вопрос", "Ответ пришёл") : { remarks: [] }),
        ask_in_discussion: () =>
          new Promise((resolve) => {
            release = () => {
              saved = true;
              resolve({ answer: "Ответ пришёл", citations: [] });
            };
          }),
      });
      const user = userEvent.setup();
      render(<Shell />);
      await screen.findByRole("heading", { level: 1, name: "Почему ядро на Rust?" });
      await user.type(await screen.findByLabelText("Вопрос"), "Вопрос");
      await user.click(screen.getByRole("button", { name: "Спросить" }));
      await screen.findByText("Блокнот думает…");

      await user.click(await within(leftPane()).findByRole("button", { name: "Что такое манифест?" }));
      await user.click(await within(leftPane()).findByRole("button", { name: "Почему ядро на Rust?" }));
      await act(async () => release());

      expect(await screen.findByText("Ответ пришёл")).toBeInTheDocument();
    });

    it("shows a damaged record of chats, and starts over from «Начать заново»", async () => {
      let damaged = true;
      const calls = mockWindow({
        chats: () => {
          if (damaged) throw { kind: "internal", message: "Ошибка обсуждения: обсуждение chats.json повреждено: EOF" };
          return [];
        },
        start_chats_over: () => {
          damaged = false;
          return "D:\\LivingDocs\\chats.damaged.json";
        },
        create_chat: () => chat("1", "Новый чат"),
      });
      const user = userEvent.setup();
      render(<Shell />);

      expect((await screen.findAllByText(/обсуждение chats.json повреждено/)).length).toBeGreaterThanOrEqual(2);
      expect(screen.queryByText("Открываю чат…")).not.toBeInTheDocument();

      await user.click(await within(leftPane()).findByRole("button", { name: "Начать заново" }));

      expect(await screen.findByRole("heading", { level: 1, name: "Новый чат" })).toBeInTheDocument();
      expect(callsOf(calls, "start_chats_over")).toEqual([{ root: PROJECT }]);
      expect(screen.getByText("Повреждённый файл сохранён: D:\\LivingDocs\\chats.damaged.json")).toBeInTheDocument();
      expect(screen.queryByText(/обсуждение chats.json повреждено/)).not.toBeInTheDocument();
    });
  });

  describe("notebook consent", () => {
    it("neither asks nor reads it with the fake provider", async () => {
      const calls = mockWindow({ get_consent: () => UNASKED });
      await renderShell();

      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
      expect(callsOf(calls, "get_consent")).toEqual([]);
    });

    it("asks a project never asked before on opening it, and saves the yes", async () => {
      let consent = UNASKED;
      const calls = mockWindow({
        get_settings: () => REAL_SETTINGS,
        get_consent: () => consent,
        set_consent: ({ allowed }) => (consent = { allowed: allowed as boolean, answered: true, problem: null }),
      });
      const user = userEvent.setup();
      render(<Shell />);

      const prompt = await screen.findByRole("dialog", { name: "Разрешить отправлять проект в Gemini Notebook?" });
      await user.click(within(prompt).getByRole("button", { name: "Разрешить" }));

      await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
      expect(callsOf(calls, "set_consent")).toEqual([{ root: PROJECT, allowed: true, replaceDamaged: false }]);
      expect(screen.getByRole("region", { name: "Чат с блокнотом" }).closest("[inert]")).toBeNull();
    });

    it("does not ask a project that already has the answer", async () => {
      const calls = mockWindow({ get_settings: () => REAL_SETTINGS, get_consent: () => GIVEN });
      await renderShell();

      expect(callsOf(calls, "get_consent")).toContainEqual({ root: PROJECT });
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    });

    it("keeps a refusal, dims the chat, files and feed, and leads from the header to the project settings", async () => {
      let consent = UNASKED;
      const calls = mockWindow({
        get_settings: () => REAL_SETTINGS,
        get_consent: () => consent,
        set_consent: ({ allowed }) => (consent = { allowed: allowed as boolean, answered: true, problem: null }),
        open_project: () => ({ state: "not_sent", summary: null, error: null, finished_at: null }),
        knowledge_status: () => ({ state: "not_sent", summary: null, error: null, finished_at: null }),
      });
      const user = userEvent.setup();
      render(<Shell />);

      await user.click(await screen.findByRole("button", { name: "Не разрешать" }));

      const allow = await screen.findByRole("button", { name: "Знания не отправляются — разрешить" });
      expect(callsOf(calls, "set_consent")).toEqual([{ root: PROJECT, allowed: false, replaceDamaged: false }]);
      expect(screen.getByRole("region", { name: "Чат с блокнотом" }).closest("[inert]")).not.toBeNull();
      expect(rightPane().querySelector("[inert]")).not.toBeNull();
      expect(leftPane().querySelector("[inert]")).not.toBeNull();

      await user.click(allow);

      const settings = screen.getByRole("dialog", { name: "Профиль и настройки" });
      expect(within(settings).getByRole("tab", { name: "Разрешения" })).toHaveAttribute("aria-selected", "true");
      expect(within(settings).getByRole("switch", { name: /Gemini Notebook/ })).not.toBeChecked();
    });

    it("says nothing is sent while the project refused even before the backend says so", async () => {
      mockWindow({ get_settings: () => REAL_SETTINGS, get_consent: () => REFUSED });
      render(<Shell />);

      expect(await screen.findByRole("button", { name: "Знания не отправляются — разрешить" })).toBeInTheDocument();
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    });

    it("holds what sends the project while the consent is still being read, and does not call it refused", async () => {
      let answer: (consent: ConsentState) => void = () => {};
      const read = new Promise<ConsentState>((resolve) => (answer = resolve));
      mockWindow({ get_settings: () => REAL_SETTINGS, get_consent: () => read, discussion: () => KEPT });
      render(<Shell />);
      const pane = await screen.findByRole("complementary", { name: "Создать" }, WINDOW_READY);
      const action = (name: string) => within(pane).getByRole("button", { name });
      await within(pane).findByRole("button", { name: "Документ" }, WINDOW_READY);

      for (const name of ["Сводка", "Сверка", "Документ"]) {
        expect(action(name)).toBeDisabled();
        expect(action(name)).not.toHaveAccessibleDescription(/не разрешена/);
      }
      expect(screen.queryByText(/не разрешена/)).not.toBeInTheDocument();

      await act(async () => answer(GIVEN));

      await waitFor(() => expect(action("Сводка")).toBeEnabled(), WINDOW_READY);
      expect(action("Сверка")).toBeEnabled();
      expect(action("Документ")).toBeEnabled();
    });

    it("calls the consent refused once the project is known to have refused", async () => {
      mockWindow({ get_settings: () => REAL_SETTINGS, get_consent: () => REFUSED, discussion: () => KEPT });
      render(<Shell />);
      const pane = await screen.findByRole("complementary", { name: "Создать" }, WINDOW_READY);

      for (const name of ["Сводка", "Сверка", "Документ"]) {
        const held = await within(pane).findByRole("button", { name }, WINDOW_READY);
        await waitFor(() => expect(held).toHaveAccessibleDescription(/не разрешена для этого проекта/), WINDOW_READY);
        expect(held).toBeDisabled();
      }
    });

    it("turns the refusal into consent from the settings and opens the project again", async () => {
      const calls = mockWindow({ get_settings: () => REAL_SETTINGS, get_consent: () => REFUSED });
      const user = userEvent.setup();
      render(<Shell />);
      await user.click(await screen.findByRole("button", { name: "Знания не отправляются — разрешить" }));

      await user.click(screen.getByRole("switch", { name: /Gemini Notebook/ }));

      await waitFor(() => expect(callsOf(calls, "set_consent")).toEqual([{ root: PROJECT, allowed: true, replaceDamaged: false }]));
      await waitFor(() => expect(callsOf(calls, "open_project").length).toBeGreaterThan(1));
      expect(screen.getByRole("region", { name: "Чат с блокнотом" }).closest("[inert]")).toBeNull();
    });

    describe("over a damaged settings file", () => {
      const DAMAGED: ConsentState = {
        allowed: false,
        answered: true,
        problem: "Файл .livingdocs.json не читается: expected value at line 1 column 1 — отправка не разрешена",
      };

      function mockDamaged(more: Parameters<typeof mockWindow>[0] = {}) {
        let consent = DAMAGED;
        return mockWindow({
          ...more,
          get_settings: () => REAL_SETTINGS,
          get_consent: () => consent,
          set_consent: ({ allowed, replaceDamaged }) => {
            if (allowed && !replaceDamaged) {
              throw { kind: "settings_damaged", message: "Файл .livingdocs.json повреждён: expected value at line 1 column 1" };
            }
            return (consent = { allowed: allowed as boolean, answered: true, problem: null });
          },
        });
      }

      async function switchOn() {
        const user = userEvent.setup();
        render(<Shell />);
        await user.click(await screen.findByRole("button", { name: "Знания не отправляются — разрешить" }));
        await user.click(screen.getByRole("switch", { name: /Gemini Notebook/ }));
        return user;
      }

      it("asks before the consent replaces it, naming where the old file stays", async () => {
        mockDamaged();
        await switchOn();

        const question = await screen.findByRole("alertdialog", { name: "Заменить повреждённый файл настроек?" });
        expect(question).toHaveAccessibleDescription(/разметка слоёв.*\.livingdocs\.damaged\.json/s);
      });

      it("leaves the file as it is on «Оставить как есть», and the project unsent", async () => {
        const calls = mockDamaged();
        const user = await switchOn();

        await user.click(await screen.findByRole("button", { name: "Оставить как есть" }));

        expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument();
        expect(callsOf(calls, "set_consent")).toEqual([{ root: PROJECT, allowed: true, replaceDamaged: false }]);
        expect(screen.getByRole("switch", { name: /Gemini Notebook/ })).not.toBeChecked();
        expect(screen.queryByText(/settings_damaged|повреждён: expected/)).not.toBeInTheDocument();
      });

      it("replaces it on «Заменить файл» and gives the consent", async () => {
        const calls = mockDamaged();
        const user = await switchOn();

        await user.click(await screen.findByRole("button", { name: "Заменить файл" }));

        await waitFor(() => expect(screen.getByRole("switch", { name: /Gemini Notebook/ })).toBeChecked());
        expect(callsOf(calls, "set_consent")).toEqual([
          { root: PROJECT, allowed: true, replaceDamaged: false },
          { root: PROJECT, allowed: true, replaceDamaged: true },
        ]);
        expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument();
      });

      it("drops the question when another project opens meanwhile, and leaves the first one's file", async () => {
        const calls = mockDamaged({ "plugin:dialog|open": () => "D:\\Other" });
        await switchOn();
        await screen.findByRole("alertdialog", { name: "Заменить повреждённый файл настроек?" });

        fireEvent.click(screen.getByRole("tab", { name: "Папка" }));
        fireEvent.click(screen.getByRole("button", { name: "Открыть другую папку…" }));

        await waitFor(() => expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument());
        expect(callsOf(calls, "set_consent")).toEqual([{ root: PROJECT, allowed: true, replaceDamaged: false }]);
      });

      it("asks the same before Claude Code's consent replaces it", async () => {
        let editModel = DAMAGED;
        const calls = mockWindow({
          get_settings: () => REAL_SETTINGS,
          get_consent: () => DAMAGED,
          get_edit_model_consent: () => editModel,
          set_edit_model_consent: ({ allowed, replaceDamaged }) => {
            if (allowed && !replaceDamaged) {
              throw { kind: "settings_damaged", message: "Файл .livingdocs.json повреждён: expected value at line 1 column 1" };
            }
            return (editModel = { allowed: allowed as boolean, answered: true, problem: null });
          },
        });
        const user = userEvent.setup();
        render(<Shell />);
        await user.click(await screen.findByRole("button", { name: "Знания не отправляются — разрешить" }));
        await user.click(screen.getByRole("switch", { name: /Claude Code/ }));

        await screen.findByRole("alertdialog", { name: "Заменить повреждённый файл настроек?" });
        await user.click(screen.getByRole("button", { name: "Заменить файл" }));

        await waitFor(() => expect(screen.getByRole("switch", { name: /Claude Code/ })).toBeChecked());
        expect(callsOf(calls, "set_edit_model_consent")).toEqual([
          { root: PROJECT, allowed: true, replaceDamaged: false },
          { root: PROJECT, allowed: true, replaceDamaged: true },
        ]);
      });
    });
  });

  describe("Claude Code consent", () => {
    const editsButton = () => screen.getByRole("button", { name: "Внести договорённости в проект" });

    function mockUnasked() {
      let consent = UNASKED;
      return mockWindow({
        get_settings: () => REAL_SETTINGS,
        discussion: () => KEPT,
        get_edit_model_consent: () => consent,
        set_edit_model_consent: ({ allowed }) => (consent = { allowed: allowed as boolean, answered: true, problem: null }),
        propose_edits: () => ({ edits: [], file_hashes: {}, warnings: [] }),
      });
    }

    it("asks on the first «Внести договорённости в проект» and runs the edit model once allowed", async () => {
      const calls = mockUnasked();
      const { user } = await renderShell();
      await screen.findByText("Почему ядро на Rust?");

      await user.click(editsButton());
      const card = screen.getByRole("dialog", { name: "Разрешить Claude Code читать проект?" });
      expect(callsOf(calls, "propose_edits")).toEqual([]);
      await user.click(within(card).getByRole("button", { name: "Разрешить и продолжить" }));

      await waitFor(() => expect(callsOf(calls, "propose_edits")).toEqual([{ root: PROJECT, chat: "1" }]));
      expect(callsOf(calls, "set_edit_model_consent")).toEqual([{ root: PROJECT, allowed: true, replaceDamaged: false }]);
    });

    it("names both purposes and the subscription's limit in the question", async () => {
      mockUnasked();
      const { user } = await renderShell();
      await screen.findByText("Почему ядро на Rust?");

      await user.click(editsButton());

      const card = screen.getByRole("dialog", { name: "Разрешить Claude Code читать проект?" });
      expect(card).toHaveAccessibleDescription(/размечает слои.*правки.*лимит вашей подписки/s);
    });

    describe("for the layers of a project not marked yet", () => {
      function mockUnmarked(allowedNotebook = GIVEN) {
        let consent = UNASKED;
        const status = (): KnowledgeStatus =>
          consent.allowed
            ? { ...FRESH, layers: { state: "marked", client: 2, docs: 5, code: 9 } }
            : { ...FRESH, layers: { state: "needs_consent" } };
        return mockWindow({
          get_settings: () => REAL_SETTINGS,
          get_consent: () => allowedNotebook,
          get_edit_model_consent: () => consent,
          set_edit_model_consent: ({ allowed }) => (consent = { allowed: allowed as boolean, answered: true, problem: null }),
          open_project: status,
          knowledge_status: status,
        });
      }

      it("asks by itself on opening and shows the layers once allowed", async () => {
        const calls = mockUnmarked();
        const { user } = await renderShell();

        const card = await screen.findByRole("dialog", { name: "Разрешить Claude Code читать проект?" });
        await user.click(within(card).getByRole("button", { name: "Разрешить и продолжить" }));

        expect(callsOf(calls, "set_edit_model_consent")).toEqual([{ root: PROJECT, allowed: true, replaceDamaged: false }]);
        await waitFor(() => expect(card).not.toBeInTheDocument());
        expect(await screen.findByText("Заказчик: 2, техдок: 5, код: 9", {}, WINDOW_READY)).toBeInTheDocument();
      });

      it("asks no more once refused", async () => {
        const calls = mockUnmarked();
        const { user } = await renderShell();

        await user.click(await screen.findByRole("button", { name: "Не сейчас" }));

        await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
        expect(callsOf(calls, "set_edit_model_consent")).toEqual([{ root: PROJECT, allowed: false, replaceDamaged: false }]);
      });
    });

    it("leads from the files waiting for a layer to «Слои» in the settings", async () => {
      const waiting: KnowledgeStatus = { ...FRESH, unmarked_files: 2 };
      mockWindow({ open_project: () => waiting, knowledge_status: () => waiting });
      const { user } = await renderShell();

      await user.click(await screen.findByRole("button", { name: "Не размечено файлов: 2" }, WINDOW_READY));

      expect(screen.getByRole("tab", { name: "Слои" })).toHaveAttribute("aria-selected", "true");
    });

    it("holds the analysis while the layers are being marked", async () => {
      const marking: KnowledgeStatus = { ...FRESH, state: "marking" };
      mockWindow({ open_project: () => marking, knowledge_status: () => marking });
      render(<Shell />);
      await screen.findByRole("button", { name: "Размечаю слои…" }, WINDOW_READY);

      expect(await within(rightPane()).findByRole("button", { name: "Сверка" }, WINDOW_READY)).toBeDisabled();
    });

    it("keeps «Не сейчас» as a refusal and does not ask again", async () => {
      const calls = mockUnasked();
      const { user } = await renderShell();
      await screen.findByText("Почему ядро на Rust?");

      await user.click(editsButton());
      await user.click(screen.getByRole("button", { name: "Не сейчас" }));

      await waitFor(() => expect(editsButton()).toBeDisabled());
      expect(editsButton()).toHaveAccessibleDescription(/запрещена в настройках проекта/);
      expect(callsOf(calls, "set_edit_model_consent")).toEqual([{ root: PROJECT, allowed: false, replaceDamaged: false }]);
      expect(callsOf(calls, "propose_edits")).toEqual([]);
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    });
  });

  describe("document tabs", () => {
    const DECISION: FeedItem = { kind: "document", path: "docs/decision.md", at: "2026-12-09T08:15:00+02:00", chat: "1", deletable: false };
    const DECISION_TEXT = "# Решение\n\nБерём Rust.\n\n## Контекст\n\nНужна скорость.\n\n## Итог\n\nЯдро на Rust.";
    const decisionView = (path: string): DocumentSource => ({ path, text: DECISION_TEXT, sha256: "sha-decision" });
    const center = () => screen.getByRole("main");
    const tabRow = () => within(center()).getByRole("tablist", { name: "Открытые" });

    async function openDecision(user: ReturnType<typeof userEvent.setup>) {
      await user.click(await within(rightPane()).findByRole("button", { name: "Открыть: Документ decision.md" }));
    }

    it("opens a document from the feed as a tab beside the chat, with its outline (С5е)", async () => {
      const calls = mockWindow({ project_feed: () => [DECISION], document_source: ({ path }) => decisionView(path as string) });
      const { user } = await renderShell();
      expect(within(center()).queryByRole("tablist")).not.toBeInTheDocument();

      await openDecision(user);

      const tabs = within(tabRow()).getAllByRole("tab");
      expect(tabs.map((tab) => tab.textContent)).toEqual(["Чат: Новый чат", "decision.md"]);
      expect(within(tabRow()).getByRole("tab", { name: "decision.md" })).toHaveAttribute("aria-selected", "true");
      const panel = within(center()).getByRole("tabpanel", { name: "decision.md" });
      expect(await within(panel).findByText("Берём Rust.")).toBeInTheDocument();
      const outline = within(panel).getByRole("navigation", { name: "Оглавление" });
      expect(within(outline).getAllByRole("button").map((item) => item.textContent)).toEqual(["Решение", "Контекст", "Итог"]);
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
      expect(callsOf(calls, "document_source")).toEqual([{ root: PROJECT, path: "docs/decision.md" }]);
    });

    it("shows «Док» over a document's tab, and the draft that comes while the tab is shown (С6а)", async () => {
      let release: (draft: DocumentDraft) => void = () => {};
      mockWindow({
        discussion: () => KEPT,
        project_feed: () => [{ kind: "document", path: "docs/decision.md", at: "2026-12-09T08:15:00+02:00", chat: "1", deletable: true }],
        document_source: ({ path }) => ({ path, text: "# Решение\n", sha256: "1" }),
        file_problems: () => ({ text: "", problems: [], notes: [] }),
        draft_document: () => new Promise((resolve) => (release = resolve)),
      });
      const { user } = await renderShell();
      await screen.findByText("Так решил автор.");
      await user.click(await within(rightPane()).findByRole("button", { name: /^Открыть: Документ/ }));
      await screen.findByRole("tab", { name: /decision\.md/, selected: true });

      await user.click(within(rightPane()).getByRole("button", { name: "Документ" }));
      await user.click(await screen.findByRole("radio", { name: "Создать новый" }));
      await user.type(screen.getByRole("textbox", { name: "Путь документа" }), "store");
      await user.click(screen.getByRole("button", { name: "Оформить" }));
      await user.click(await screen.findByRole("button", { name: "Свернуть" }));
      await act(async () => release({ path: "docs/adr/0001-store.md", text: "# А\n", base_hash: null, diff: [], warnings: [] }));

      expect(screen.getByRole("dialog", { name: "Черновик: docs/adr/0001-store.md" })).toBeVisible();
      expect(screen.getByRole("tab", { name: /decision\.md/, selected: true })).toBeInTheDocument();
    });

    it("closes the tab of a document deleted in the feed and reads the project's files again", async () => {
      let gone = false;
      const calls = mockWindow({
        project_feed: () => (gone ? [] : [{ ...DECISION, deletable: true }]),
        document_source: ({ path }) => decisionView(path as string),
        delete_feed_item: () => {
          gone = true;
          return null;
        },
      });
      const { user } = await renderShell();
      await openDecision(user);
      await within(center()).findByText("Берём Rust.");
      await waitFor(() => expect(callsOf(calls, "project_files").length).toBeGreaterThan(0));
      const filesRead = callsOf(calls, "project_files").length;

      await deleteFromFeed(user, /^Открыть: Документ/);

      await waitFor(() => expect(within(center()).queryByRole("tablist")).not.toBeInTheDocument());
      await waitFor(() => expect(callsOf(calls, "project_files").length).toBeGreaterThan(filesRead));
    });

    it("moves the tab of a document renamed in the feed to its new path and reads the project's files again", async () => {
      const RENAMED = "docs/Решение.md";
      let renamed = false;
      const calls = mockWindow({
        project_feed: () => [{ ...DECISION, path: renamed ? RENAMED : DECISION.path }],
        document_source: ({ path }) => decisionView(path as string),
        rename_feed_item: () => {
          renamed = true;
          return RENAMED;
        },
      });
      const { user } = await renderShell();
      await openDecision(user);
      await within(center()).findByText("Берём Rust.");
      await waitFor(() => expect(callsOf(calls, "project_files").length).toBeGreaterThan(0));
      const filesRead = callsOf(calls, "project_files").length;

      await renameInFeed(user, /^Открыть: Документ/, "Решение");

      const tab = await within(tabRow()).findByRole("tab", { name: "Решение.md" });
      expect(tab).toHaveAttribute("aria-selected", "true");
      expect(within(tabRow()).queryByRole("tab", { name: "decision.md" })).not.toBeInTheDocument();
      await waitFor(() => expect(callsOf(calls, "document_source")).toContainEqual({ root: PROJECT, path: RENAMED }));
      await waitFor(() => expect(callsOf(calls, "project_files").length).toBeGreaterThan(filesRead));
    });

    it("goes back to the chat with its draft kept, then back to the document as it was (С5е)", async () => {
      const calls = mockWindow({ project_feed: () => [DECISION], document_source: ({ path }) => decisionView(path as string) });
      const { user } = await renderShell();
      await user.type(screen.getByLabelText("Вопрос"), "черновик вопроса");
      await openDecision(user);
      await within(center()).findByText("Берём Rust.");

      await user.click(within(tabRow()).getByRole("tab", { name: "Чат: Новый чат" }));

      expect(within(tabRow()).getByRole("tab", { name: "Чат: Новый чат" })).toHaveAttribute("aria-selected", "true");
      expect(screen.getByLabelText("Вопрос")).toHaveValue("черновик вопроса");
      expect(within(center()).queryByText("Берём Rust.")).not.toBeVisible();

      await user.click(within(tabRow()).getByRole("tab", { name: "decision.md" }));

      expect(within(center()).getByText("Берём Rust.")).toBeVisible();
      expect(callsOf(calls, "document_source")).toHaveLength(1);
    });

    it("switches to the document's tab when it is opened again, with no second tab (С5е)", async () => {
      mockWindow({ project_feed: () => [DECISION], document_source: ({ path }) => decisionView(path as string) });
      const { user } = await renderShell();
      await openDecision(user);
      await user.click(within(tabRow()).getByRole("tab", { name: "Чат: Новый чат" }));

      await openDecision(user);

      expect(within(tabRow()).getAllByRole("tab")).toHaveLength(2);
      expect(within(tabRow()).getByRole("tab", { name: "decision.md" })).toHaveAttribute("aria-selected", "true");
    });

    it("drops the tab row once «×» closes the last document, showing the chat (С5е)", async () => {
      mockWindow({ project_feed: () => [DECISION], document_source: ({ path }) => decisionView(path as string) });
      const { user } = await renderShell();
      await openDecision(user);

      await user.click(within(tabRow()).getByRole("button", { name: "Закрыть decision.md" }));

      expect(within(center()).queryByRole("tablist")).not.toBeInTheDocument();
      expect(within(center()).queryByText("Берём Rust.")).not.toBeInTheDocument();
      expect(screen.getByLabelText("Вопрос")).toBeVisible();
    });

    it("shows the chat tab when a chat is opened from the list, keeping the document's tab", async () => {
      const second: ChatEntry = { ...FIRST_CHAT, id: "2", title: "Про сводки" };
      mockWindow({ chats: () => [FIRST_CHAT, second], project_feed: () => [DECISION], document_source: ({ path }) => decisionView(path as string) });
      const { user } = await renderShell();
      await openDecision(user);

      await user.click(await within(leftPane()).findByRole("button", { name: "Про сводки" }));

      const chatTab = await within(tabRow()).findByRole("tab", { name: "Чат: Про сводки" });
      expect(chatTab).toHaveAttribute("aria-selected", "true");
      expect(within(tabRow()).getByRole("tab", { name: "decision.md" })).toHaveAttribute("aria-selected", "false");
      expect(screen.getByLabelText("Вопрос")).toBeVisible();
    });

    it("closes the tabs when the project is closed", async () => {
      mockWindow({ project_feed: () => [DECISION], document_source: ({ path }) => decisionView(path as string) });
      const { user } = await renderShell();
      await openDecision(user);
      const settings = await openSettings(user);
      await user.click(within(settings).getByRole("tab", { name: "Режим" }));

      await user.click(within(settings).getByRole("radio", { name: /Обычный/ }));

      expect(await screen.findByRole("button", { name: "Открыть папку проекта…" })).toBeInTheDocument();
      expect(within(center()).queryByRole("tablist")).not.toBeInTheDocument();
      expect(within(center()).queryByText("Берём Rust.")).not.toBeInTheDocument();
    });

    it("closes the tabs when another folder is picked, and they stay closed back in the first one", async () => {
      const folders = ["D:\\Other", PROJECT];
      mockWindow({
        get_settings: () => REAL_SETTINGS,
        "plugin:dialog|open": () => folders.shift(),
        project_feed: () => [DECISION],
        document_source: ({ path }) => decisionView(path as string),
      });
      const { user } = await renderShell();
      await openDecision(user);
      const pickFolder = async () => {
        const settings = await openSettings(user);
        await user.click(within(settings).getByRole("tab", { name: "Папка" }));
        await user.click(within(settings).getByRole("button", { name: "Открыть другую папку…" }));
        await user.click(screen.getByRole("button", { name: "Профиль и настройки" }));
      };

      await pickFolder();
      await waitFor(() => expect(within(center()).queryByRole("tablist")).not.toBeInTheDocument());
      await pickFolder();

      await within(rightPane()).findByRole("button", { name: "Открыть: Документ decision.md" });
      expect(within(center()).queryByRole("tablist")).not.toBeInTheDocument();
    });

    it("closes the tabs when the test project is reset, though it opens at the same folder", async () => {
      const calls = mockWindow({ project_feed: () => [DECISION], document_source: ({ path }) => decisionView(path as string) });
      const { user } = await renderShell();
      await openDecision(user);
      const settings = await openSettings(user);
      await user.click(within(settings).getByRole("tab", { name: "Папка" }));

      await user.click(within(settings).getByRole("button", { name: "Сбросить тестовый проект" }));
      await user.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Сбросить" }));

      await waitFor(() => expect(callsOf(calls, "reset_test_project")).toHaveLength(1));
      await screen.findByLabelText("Вопрос");
      expect(within(center()).queryByRole("tablist")).not.toBeInTheDocument();
    });

    it("says «Файл не найден» in the tab for a file deleted outside the app, and the feed drops its card (С5и)", async () => {
      let gone = false;
      mockWindow({
        project_feed: () => (gone ? [] : [DECISION]),
        document_source: () => {
          gone = true;
          return Promise.reject({ kind: "refused", message: "docs/decision.md не прочитан" } satisfies CommandError);
        },
      });
      const { user } = await renderShell();

      await openDecision(user);

      const panel = within(center()).getByRole("tabpanel", { name: "decision.md" });
      expect(await within(panel).findByRole("alert")).toHaveTextContent(/^Файл не найден$/);
      await waitFor(() => expect(within(rightPane()).queryByRole("button", { name: "Открыть: Документ decision.md" })).not.toBeInTheDocument());
    });

    it("reads the file anew when its open tab is opened again, so a passing refusal or an older text does not stay", async () => {
      const reads = [
        () => Promise.reject({ kind: "busy", message: "Файл занят" } satisfies CommandError),
        () => decisionView("docs/decision.md"),
      ];
      const calls = mockWindow({ project_feed: () => [DECISION], document_source: () => reads.shift()!() });
      const { user } = await renderShell();
      await openDecision(user);
      const panel = within(center()).getByRole("tabpanel", { name: "decision.md" });
      expect(await within(panel).findByRole("alert")).toHaveTextContent("Файл занят");

      await openDecision(user);

      expect(await within(panel).findByText("Берём Rust.")).toBeInTheDocument();
      expect(within(panel).queryByRole("alert")).not.toBeInTheDocument();
      expect(callsOf(calls, "document_source")).toHaveLength(2);
    });

    it("tells another refusal as it is while the feed still lists the file", async () => {
      mockWindow({
        project_feed: () => [DECISION],
        document_source: () => Promise.reject({ kind: "refused", message: "Файл не в блокноте: docs/decision.md" } satisfies CommandError),
      });
      const { user } = await renderShell();

      await openDecision(user);

      const panel = within(center()).getByRole("tabpanel", { name: "decision.md" });
      expect(await within(panel).findByRole("alert")).toHaveTextContent("Файл не в блокноте: docs/decision.md");
    });

    describe("editing", () => {
      const decisionTab = () => within(tabRow()).getByRole("tab", { name: /^decision\.md/ });
      const decisionPanel = () => within(center()).getByRole("tabpanel", { name: /^decision\.md/ });

      async function editDecision(user: ReturnType<typeof userEvent.setup>, typed: string) {
        await openDecision(user);
        await within(decisionPanel()).findByText("Берём Rust.");
        await user.click(within(decisionPanel()).getByRole("button", { name: "Править весь файл" }));
        await user.type(within(decisionPanel()).getByRole("textbox", { name: "Текст документа" }), typed);
      }

      it("marks a tab with edits, saves them with the base it read, and puts back the disk's text on «Отменить правки» (С5л)", async () => {
        const calls = mockWindow({
          project_feed: () => [DECISION],
          document_source: ({ path }) => decisionView(path as string),
          save_document: () => ({ state: "saved", sha256: "sha-saved" }),
        });
        const { user } = await renderShell();

        await editDecision(user, " Ещё.");

        expect(decisionTab()).toHaveTextContent("decision.md ●");
        expect(within(decisionPanel()).getByText("● не сохранено")).toBeInTheDocument();
        await user.pointer({ keys: "[MouseRight]", target: within(rightPane()).getByRole("button", { name: /^Открыть: Документ/ }) });
        await user.click(screen.getByRole("menuitem", { name: "Переименовать" }));
        const renaming = screen.getByRole("dialog", { name: "Переименовать документ" });
        expect(renaming).toHaveTextContent("Сохраните правку документа, прежде чем переименовать");
        await user.click(within(renaming).getByRole("button", { name: "Отмена" }));
        await user.click(within(decisionPanel()).getByRole("button", { name: "Сохранить" }));
        expect(await within(decisionPanel()).findByText("Сохранено в docs/decision.md")).toBeInTheDocument();
        expect(callsOf(calls, "save_document")).toEqual([
          { root: PROJECT, path: "docs/decision.md", text: `${DECISION_TEXT} Ещё.`, base: "sha-decision" },
        ]);
        expect(decisionTab()).toHaveTextContent(/^decision\.md$/);
        expect(within(decisionPanel()).queryByText("● не сохранено")).not.toBeInTheDocument();
        expect(within(decisionPanel()).getByRole("button", { name: "Сохранить" })).toBeDisabled();

        const field = within(decisionPanel()).getByRole("textbox", { name: "Текст документа" });
        await user.type(field, " И ещё.");
        await user.click(within(decisionPanel()).getByRole("button", { name: "Отменить правки" }));

        expect(field).toHaveValue(`${DECISION_TEXT} Ещё.`);
        expect(decisionTab()).toHaveTextContent(/^decision\.md$/);
        expect(within(decisionPanel()).queryByRole("button", { name: "Отменить правки" })).not.toBeInTheDocument();
      });

      it("does not overwrite a file changed on disk, and offers to read it again or to save anyway (С5л)", async () => {
        let disk: DocumentSource = decisionView("docs/decision.md");
        const saves: unknown[] = [];
        mockWindow({
          project_feed: () => [DECISION],
          document_source: () => disk,
          save_document: (args) => {
            saves.push(args);
            return args.base === "sha-claude" ? { state: "saved", sha256: "sha-mine" } : { state: "changed", sha256: "sha-claude" };
          },
        });
        const { user } = await renderShell();
        await editDecision(user, " Моя правка.");

        await user.click(within(decisionPanel()).getByRole("button", { name: "Сохранить" }));

        expect(await within(decisionPanel()).findByRole("alert")).toHaveTextContent("Файл изменился на диске — правки не сохранены");
        expect(decisionTab()).toHaveTextContent("decision.md ●");
        await user.click(within(decisionPanel()).getByRole("button", { name: "Всё равно сохранить" }));
        expect(await within(decisionPanel()).findByText("Сохранено в docs/decision.md")).toBeInTheDocument();
        expect(saves).toEqual([
          { root: PROJECT, path: "docs/decision.md", text: `${DECISION_TEXT} Моя правка.`, base: "sha-decision" },
          { root: PROJECT, path: "docs/decision.md", text: `${DECISION_TEXT} Моя правка.`, base: "sha-claude" },
        ]);

        disk = { path: "docs/decision.md", text: "# Решение\n\nПравка Claude Code.", sha256: "sha-claude-2" };
        await user.type(within(decisionPanel()).getByRole("textbox", { name: "Текст документа" }), " Ещё.");
        await user.click(within(decisionPanel()).getByRole("button", { name: "Сохранить" }));
        await within(decisionPanel()).findByRole("alert");
        await user.click(within(decisionPanel()).getByRole("button", { name: "Перечитать с диска" }));

        expect(await within(decisionPanel()).findByRole("textbox", { name: "Текст документа" })).toHaveValue("# Решение\n\nПравка Claude Code.");
        expect(decisionTab()).toHaveTextContent(/^decision\.md$/);
        expect(within(decisionPanel()).queryByRole("alert")).not.toBeInTheDocument();
      });

      it("asks before «×» closes a tab with edits: «Отмена» keeps it, «Не сохранять» drops them, «Сохранить и закрыть» writes them (С5л)", async () => {
        const calls = mockWindow({
          project_feed: () => [DECISION],
          document_source: ({ path }) => decisionView(path as string),
          save_document: () => ({ state: "saved", sha256: "sha-saved" }),
        });
        const { user } = await renderShell();
        const question = () => within(center()).queryByRole("group", { name: "Несохранённые правки" });
        const closeDecision = () => user.click(within(tabRow()).getByRole("button", { name: "Закрыть decision.md" }));
        await editDecision(user, " Ещё.");

        await closeDecision();
        expect(question()).toHaveTextContent("В decision.md есть несохранённые правки");
        await user.click(within(question()!).getByRole("button", { name: "Отмена" }));
        expect(question()).not.toBeInTheDocument();
        expect(decisionTab()).toHaveTextContent("decision.md ●");

        await closeDecision();
        await user.click(within(question()!).getByRole("button", { name: "Не сохранять" }));
        expect(within(center()).queryByRole("tablist")).not.toBeInTheDocument();
        expect(callsOf(calls, "save_document")).toEqual([]);

        await editDecision(user, " Снова.");
        await closeDecision();
        await user.click(within(question()!).getByRole("button", { name: "Сохранить и закрыть" }));
        await waitFor(() => expect(within(center()).queryByRole("tablist")).not.toBeInTheDocument());
        expect(callsOf(calls, "save_document")).toEqual([
          { root: PROJECT, path: "docs/decision.md", text: `${DECISION_TEXT} Снова.`, base: "sha-decision" },
        ]);
      });

      describe("and its file opened in a window over them", () => {
        const PATH = "docs/decision.md";
        /** Opens the source of the decision from «Файлы», over its tab. */
        async function openWindow(user: ReturnType<typeof userEvent.setup>) {
          await user.click(within(leftPane()).getByRole("tab", { name: "Файлы" }));
          await user.click(within(await within(leftPane()).findByRole("treeitem", { name: PATH })).getByRole("button"));
          const dialog = await screen.findByRole("dialog", { name: PATH });
          await user.click(await within(dialog).findByRole("radio", { name: "Исходник" }));
          return dialog;
        }
        const files = {
          project_feed: () => [DECISION],
          project_files: (): PackageFiles[] => [{ name: "Описание проекта", kind: "docs", files: [PATH], state: "in_notebook" }],
          open_file: () => ({ path: PATH, kind: "docs", page: null, before: DECISION_TEXT, marked: null, after: "" }),
          file_problems: () => ({ text: DECISION_TEXT, problems: [], notes: [] }),
          save_document: () => ({ state: "saved", sha256: "sha-saved" }),
        };

        it("does not let the window save over the edits of the tab, and says so (С10)", async () => {
          const calls = mockWindow({ ...files, document_source: ({ path }) => decisionView(path as string) });
          const { user } = await renderShell();
          await editDecision(user, " Ещё.");

          const dialog = await openWindow(user);

          expect(await within(dialog).findByText(/^Только чтение: файл открыт с несохранёнными правками во вкладке/)).toBeInTheDocument();
          expect(within(dialog).queryByRole("button", { name: "Сохранить" })).not.toBeInTheDocument();
          fireEvent.keyDown(document, { key: "s", code: "KeyS", ctrlKey: true });
          expect(callsOf(calls, "save_document")).toEqual([]);
          expect(decisionTab()).toHaveTextContent("decision.md ●");
        });

        it("reads the tab again once the window saved the document", async () => {
          let disk = DECISION_TEXT;
          mockWindow({
            ...files,
            document_source: () => ({ path: PATH, text: disk, sha256: "sha" }),
            save_document: ({ text }) => {
              disk = text as string;
              return { state: "saved", sha256: "sha-saved" };
            },
          });
          const { user } = await renderShell();
          await openDecision(user);
          expect(await within(decisionPanel()).findByText("Берём Rust.")).toBeInTheDocument();
          const dialog = await openWindow(user);
          await waitFor(() => expect(editorRoot(dialog)).not.toBeNull());

          typeOver(dialog, "Берём Rust.", "Берём Go.");
          await user.click(within(dialog).getByRole("button", { name: "Сохранить" }));

          expect(await within(decisionPanel()).findByText("Берём Go.")).toBeInTheDocument();
          expect(decisionTab()).toHaveAttribute("aria-selected", "true");
        });
      });

      describe("and the app closed by its cross or from the tray", () => {
        const CODE = "src/tips.ts";
        const CODE_TEXT = "const TIPS = 5;\n";
        const backend = {
          project_feed: () => [DECISION],
          project_files: (): PackageFiles[] => [{ name: "Код: src", kind: "code", files: [CODE], state: "in_notebook" }],
          open_file: () => ({ path: CODE, kind: "code", page: null, before: CODE_TEXT, marked: null, after: "" }),
          document_source: ({ path }: Record<string, unknown>) =>
            path === CODE ? { path: CODE, text: CODE_TEXT, sha256: "sha-code" } : decisionView(path as string),
          file_problems: ({ text }: Record<string, unknown>) => ({ text, problems: [], notes: [] }),
          save_document: () => ({ state: "saved", sha256: "sha-saved" }),
          show_window: () => null,
          "plugin:window|destroy": () => null,
        };
        /** What the app tells the window when it is about to be closed. */
        const close = () => act(() => emit("tauri://close-requested"));
        const question = () => screen.queryByRole("alertdialog", { name: "Сохранить правки?" });
        const answer = (user: ReturnType<typeof userEvent.setup>, name: string) =>
          user.click(within(question()!).getByRole("button", { name }));
        const closed = (calls: Parameters<typeof callsOf>[0]) => callsOf(calls, "plugin:window|destroy").length;

        /** Opens the code from «Файлы» and types in it. */
        async function editCode(user: ReturnType<typeof userEvent.setup>) {
          await user.click(within(leftPane()).getByRole("tab", { name: "Файлы" }));
          await user.click(within(await within(leftPane()).findByRole("treeitem", { name: CODE })).getByRole("button"));
          const dialog = await screen.findByRole("dialog", { name: CODE });
          await waitFor(() => expect(editorRoot(dialog)).not.toBeNull());
          typeOver(dialog, "5", "10");
          return dialog;
        }

        it("asks nothing while there is nothing to save, the closing left to the app", async () => {
          const calls = mockWindow(backend);
          const { user } = await renderShell();
          await openDecision(user);

          await close();

          expect(question()).toBeNull();
          expect(closed(calls)).toBe(0);
          expect(callsOf(calls, "show_window")).toEqual([]);
        });

        it("asks about the edits of a tab: «Вернуться» keeps them, «Не сохранять» closes the app without them", async () => {
          const calls = mockWindow(backend);
          const { user } = await renderShell();
          await editDecision(user, " Ещё.");

          await close();
          expect(question()).toHaveTextContent("В decision.md есть несохранённые правки");
          expect(callsOf(calls, "show_window")).toHaveLength(1);
          await answer(user, "Вернуться");
          expect(question()).toBeNull();
          expect(decisionTab()).toHaveTextContent("decision.md ●");
          expect(closed(calls)).toBe(0);

          await close();
          await answer(user, "Не сохранять");
          await waitFor(() => expect(closed(calls)).toBe(1));
          expect(callsOf(calls, "save_document")).toEqual([]);
        });

        it("saves the edits of the tabs and of the opened file, each under its own name, and only then closes", async () => {
          const calls = mockWindow(backend);
          const { user } = await renderShell();
          await editDecision(user, " Ещё.");
          await editCode(user);

          await close();
          expect(question()).toHaveTextContent("Несохранённые правки в decision.md, tips.ts");
          await answer(user, "Сохранить");

          await waitFor(() => expect(closed(calls)).toBe(1));
          expect(callsOf(calls, "save_document")).toEqual([
            { root: PROJECT, path: "docs/decision.md", text: `${DECISION_TEXT} Ещё.`, base: "sha-decision" },
            { root: PROJECT, path: CODE, text: "const TIPS = 10;\n", base: "sha-code" },
          ]);
          const order = calls.map(({ cmd }) => cmd);
          expect(order.lastIndexOf("save_document")).toBeLessThan(order.indexOf("plugin:window|destroy"));
        });

        it("does not close over a file that could not be saved, and shows why", async () => {
          const calls = mockWindow({ ...backend, save_document: () => ({ state: "changed", sha256: "sha-theirs" }) });
          const { user } = await renderShell();
          await editDecision(user, " Ещё.");
          await user.click(within(tabRow()).getByRole("tab", { name: /^Чат/ }));

          await close();
          await answer(user, "Сохранить");

          expect(await within(decisionPanel()).findByRole("alert")).toHaveTextContent("Файл изменился на диске — правки не сохранены");
          expect(decisionTab()).toHaveAttribute("aria-selected", "true");
          expect(question()).toBeNull();
          expect(closed(calls)).toBe(0);
        });

        it("asks once: the file's own question gives way, and Esc answers this one alone", async () => {
          const calls = mockWindow(backend);
          const { user } = await renderShell();
          const dialog = await editCode(user);
          await user.click(within(dialog).getByRole("button", { name: "Закрыть" }));
          expect(question()).toBeInTheDocument();

          await close();
          await close();
          expect(screen.getAllByRole("alertdialog")).toHaveLength(1);
          await user.keyboard("{Control>}s{/Control}");
          expect(callsOf(calls, "save_document")).toEqual([]);
          await user.keyboard("{Escape}");

          expect(question()).toBeNull();
          expect(screen.getByRole("dialog", { name: CODE })).toBeInTheDocument();
          expect(textIn(dialog)).toBe("const TIPS = 10;\n");
          expect(closed(calls)).toBe(0);
        });

        it("asks nothing more once the edits are saved", async () => {
          const calls = mockWindow(backend);
          const { user } = await renderShell();
          const dialog = await editCode(user);
          await user.click(within(dialog).getByRole("button", { name: "Сохранить" }));
          await waitFor(() => expect(within(dialog).getByRole("status", { name: "Правки" })).toHaveTextContent("Сохранено"));

          await close();

          expect(question()).toBeNull();
          expect(closed(calls)).toBe(0);
        });

        describe("or its page loaded anew", () => {
          const reload = vi.fn();
          beforeEach(() => {
            reload.mockReset();
            vi.stubGlobal("location", { ...window.location, reload });
          });
          afterEach(() => vi.unstubAllGlobals());

          /** Presses a key of the browser's own; true when the browser is left to do what it does by it. */
          const press = (init: KeyboardEventInit) => {
            let left = true;
            act(() => void (left = fireEvent.keyDown(document.activeElement ?? document.body, init)));
            return left;
          };
          const F5 = { key: "F5", code: "F5" };
          /** The browser is about to leave the page by itself, as by «Обновить» of its menu; true when it may at once. */
          const leave = () => window.dispatchEvent(new Event("beforeunload", { cancelable: true }));

          it("leaves F5 to the browser while there is nothing to save", async () => {
            mockWindow(backend);
            const { user } = await renderShell();
            await openDecision(user);

            expect(press(F5)).toBe(true);
            expect(leave()).toBe(true);
            expect(question()).toBeNull();
          });

          it("asks at F5: «Вернуться» keeps the edits, «Не сохранять» loads the page anew without them", async () => {
            const calls = mockWindow(backend);
            const { user } = await renderShell();
            await editDecision(user, " Ещё.");

            expect(press(F5)).toBe(false);
            expect(question()).toHaveTextContent("В decision.md есть несохранённые правки");
            await answer(user, "Вернуться");
            expect(question()).toBeNull();
            expect(decisionTab()).toHaveTextContent("decision.md ●");
            expect(reload).not.toHaveBeenCalled();

            press(F5);
            await answer(user, "Не сохранять");
            expect(reload).toHaveBeenCalledTimes(1);
            expect(callsOf(calls, "save_document")).toEqual([]);
            expect(closed(calls)).toBe(0);
          });

          it.each([
            ["Ctrl+R", { key: "r", code: "KeyR", ctrlKey: true }],
            ["Ctrl+R on a Russian layout", { key: "к", code: "KeyR", ctrlKey: true }],
            ["Ctrl+Shift+R", { key: "R", code: "KeyR", ctrlKey: true, shiftKey: true }],
            ["Ctrl+F5", { ...F5, ctrlKey: true }],
          ])("saves the opened file at %s and only then loads the page anew, the app left open", async (_, init) => {
            const calls = mockWindow(backend);
            const { user } = await renderShell();
            await editCode(user);
            reload.mockImplementation(() => {
              expect(callsOf(calls, "save_document")).toHaveLength(1);
              expect(leave()).toBe(true);
            });

            expect(press(init)).toBe(false);
            await answer(user, "Сохранить");

            await waitFor(() => expect(reload).toHaveBeenCalledTimes(1));
            expect(callsOf(calls, "save_document")).toEqual([{ root: PROJECT, path: CODE, text: "const TIPS = 10;\n", base: "sha-code" }]);
            expect(closed(calls)).toBe(0);
          });

          it("does not load the page anew over a file that could not be saved, and shows why", async () => {
            mockWindow({ ...backend, save_document: () => ({ state: "changed", sha256: "sha-theirs" }) });
            const { user } = await renderShell();
            await editDecision(user, " Ещё.");

            press(F5);
            await answer(user, "Сохранить");

            expect(await within(decisionPanel()).findByRole("alert")).toHaveTextContent("Файл изменился на диске — правки не сохранены");
            expect(reload).not.toHaveBeenCalled();
            expect(leave()).toBe(false);
          });

          it("holds a page the browser itself is about to leave, until its edits are given up", async () => {
            mockWindow(backend);
            const { user } = await renderShell();
            await editDecision(user, " Ещё.");
            expect(leave()).toBe(false);

            press(F5);
            reload.mockImplementation(() => expect(leave()).toBe(true));
            await answer(user, "Не сохранять");

            expect(reload).toHaveBeenCalledTimes(1);
          });

          it("closes the app when that was asked, F5 pressed over the question changing nothing", async () => {
            const calls = mockWindow(backend);
            const { user } = await renderShell();
            await editDecision(user, " Ещё.");

            await close();
            expect(press(F5)).toBe(false);
            expect(screen.getAllByRole("alertdialog")).toHaveLength(1);
            await answer(user, "Не сохранять");

            await waitFor(() => expect(closed(calls)).toBe(1));
            expect(reload).not.toHaveBeenCalled();
          });
        });
      });

      it("asks the same before the mode changes with edits: «Отмена» keeps the mode and the tab, «Не сохранять» changes it (С5л)", async () => {
        const calls = mockWindow({ project_feed: () => [DECISION], document_source: ({ path }) => decisionView(path as string) });
        const { user } = await renderShell();
        const question = () => within(center()).queryByRole("group", { name: "Несохранённые правки" });
        const switchToNormal = async () => {
          const settings = await openSettings(user);
          await user.click(within(settings).getByRole("tab", { name: "Режим" }));
          await user.click(within(settings).getByRole("radio", { name: /Обычный/ }));
        };
        await editDecision(user, " Ещё.");

        await switchToNormal();
        expect(question()).toHaveTextContent("В decision.md есть несохранённые правки");
        expect(callsOf(calls, "save_settings")).toEqual([]);
        await user.click(within(question()!).getByRole("button", { name: "Отмена" }));
        expect(decisionTab()).toHaveTextContent("decision.md ●");
        expect(callsOf(calls, "save_settings")).toEqual([]);

        await switchToNormal();
        await user.click(within(question()!).getByRole("button", { name: "Не сохранять" }));

        await waitFor(() => expect(callsOf(calls, "save_settings")).toEqual([{ settings: { ...FAKE_SETTINGS, mode: "normal" } }]));
        expect(await screen.findByRole("button", { name: "Открыть папку проекта…" })).toBeInTheDocument();
        expect(within(center()).queryByRole("tablist")).not.toBeInTheDocument();
      });

      it("asks the same before an own folder opens from the test mode: «Отмена» keeps both, «Не сохранять» goes on (С2в)", async () => {
        const calls = mockWindow({
          project_feed: () => [DECISION],
          document_source: ({ path }) => decisionView(path as string),
          "plugin:dialog|open": () => "D:\\Other",
        });
        const { user } = await renderShell();
        const question = () => within(center()).queryByRole("group", { name: "Несохранённые правки" });
        const openOwnFolder = async () => {
          const settings = await openSettings(user);
          await user.click(within(settings).getByRole("tab", { name: "Папка" }));
          await user.click(within(settings).getByRole("button", { name: "Открыть свою папку…" }));
        };
        await editDecision(user, " Ещё.");

        await openOwnFolder();
        expect(await within(center()).findByRole("group", { name: "Несохранённые правки" })).toHaveTextContent(
          "В decision.md есть несохранённые правки",
        );
        await user.click(within(question()!).getByRole("button", { name: "Отмена" }));
        expect(decisionTab()).toHaveTextContent("decision.md ●");
        expect(callsOf(calls, "save_settings")).toEqual([]);

        await openOwnFolder();
        await user.click(within(await within(center()).findByRole("group", { name: "Несохранённые правки" })).getByRole("button", { name: "Не сохранять" }));

        await waitFor(() => expect(callsOf(calls, "save_settings")).toEqual([{ settings: { ...FAKE_SETTINGS, mode: "normal" } }]));
        await waitFor(() => expect(callsOf(calls, "open_project")).toContainEqual({ root: "D:\\Other" }));
      });

      it("asks the same before another folder is picked with edits, and opens it only once let go", async () => {
        const calls = mockWindow({
          get_settings: () => REAL_SETTINGS,
          "plugin:dialog|open": () => "D:\\Other",
          project_feed: () => [DECISION],
          document_source: ({ path }) => decisionView(path as string),
        });
        const { user } = await renderShell();
        const question = () => within(center()).queryByRole("group", { name: "Несохранённые правки" });
        await editDecision(user, " Ещё.");

        const settings = await openSettings(user);
        await user.click(within(settings).getByRole("tab", { name: "Папка" }));
        await user.click(within(settings).getByRole("button", { name: "Открыть другую папку…" }));

        expect(await within(center()).findByRole("group", { name: "Несохранённые правки" })).toBeInTheDocument();
        expect(callsOf(calls, "open_project")).not.toContainEqual({ root: "D:\\Other" });
        await user.click(within(question()!).getByRole("button", { name: "Не сохранять" }));
        await waitFor(() => expect(callsOf(calls, "open_project")).toContainEqual({ root: "D:\\Other" }));
      });

      it("asks before the test project is reset with edits, and resets only once let go", async () => {
        const calls = mockWindow({ project_feed: () => [DECISION], document_source: ({ path }) => decisionView(path as string) });
        const { user } = await renderShell();
        const question = () => within(center()).queryByRole("group", { name: "Несохранённые правки" });
        await editDecision(user, " Ещё.");

        const settings = await openSettings(user);
        await user.click(within(settings).getByRole("tab", { name: "Папка" }));
        await user.click(within(settings).getByRole("button", { name: "Сбросить тестовый проект" }));
        await user.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Сбросить" }));

        expect(await within(center()).findByRole("group", { name: "Несохранённые правки" })).toBeInTheDocument();
        expect(callsOf(calls, "reset_test_project")).toEqual([]);
        await user.click(within(question()!).getByRole("button", { name: "Не сохранять" }));
        await waitFor(() => expect(callsOf(calls, "reset_test_project")).toHaveLength(1));
      });

      it("keeps the base it read when the tab is opened again with edits, so a file changed since is not overwritten", async () => {
        let disk: DocumentSource = decisionView("docs/decision.md");
        const calls = mockWindow({
          project_feed: () => [DECISION],
          document_source: () => disk,
          save_document: (args) => (args.base === disk.sha256 ? { state: "saved", sha256: "sha-mine" } : { state: "changed", sha256: disk.sha256 }),
        });
        const { user } = await renderShell();
        await editDecision(user, " Моя правка.");
        disk = { path: "docs/decision.md", text: "# Решение\n\nПравка после git pull.", sha256: "sha-pulled" };

        await openDecision(user);

        expect(await within(decisionPanel()).findByRole("alert")).toHaveTextContent("Файл изменился на диске — правки не сохранены");
        expect(within(decisionPanel()).getByRole("textbox", { name: "Текст документа" })).toHaveValue(`${DECISION_TEXT} Моя правка.`);
        await user.click(within(decisionPanel()).getByRole("button", { name: "Сохранить" }));
        await waitFor(() => expect(callsOf(calls, "save_document")).toHaveLength(1));
        expect(callsOf(calls, "save_document")[0]).toMatchObject({ base: "sha-decision" });
        expect(decisionTab()).toHaveTextContent("decision.md ●");
      });

      it("keeps the edits when the file cannot be read again, and does not close the tab on «Сохранить и закрыть» unsaved", async () => {
        let gone = false;
        const calls = mockWindow({
          project_feed: () => (gone ? [] : [DECISION]),
          document_source: ({ path }) =>
            gone ? Promise.reject({ kind: "refused", message: "docs/decision.md: файл не найден" } satisfies CommandError) : decisionView(path as string),
          save_document: () => ({ state: "missing" }),
        });
        const { user } = await renderShell();
        await editDecision(user, " Моя правка.");
        gone = true;

        await openDecision(user);

        expect(await within(decisionPanel()).findByRole("alert")).toHaveTextContent(/^Файл не найден$/);
        expect(within(decisionPanel()).getByRole("textbox", { name: "Текст документа" })).toHaveValue(`${DECISION_TEXT} Моя правка.`);
        await user.click(within(tabRow()).getByRole("button", { name: "Закрыть decision.md" }));
        await user.click(within(center()).getByRole("button", { name: "Сохранить и закрыть" }));
        await waitFor(() => expect(callsOf(calls, "save_document")).toHaveLength(1));
        expect(decisionTab()).toHaveTextContent("decision.md ●");
      });

      it("says «Файл не найден» for a file deleted while edited, keeps the edits and reads the feed again (С5и)", async () => {
        let gone = false;
        mockWindow({
          project_feed: () => (gone ? [] : [DECISION]),
          document_source: ({ path }) => decisionView(path as string),
          save_document: () => {
            gone = true;
            return { state: "missing" };
          },
        });
        const { user } = await renderShell();
        await editDecision(user, " Моя правка.");

        await user.click(within(decisionPanel()).getByRole("button", { name: "Сохранить" }));

        expect(await within(decisionPanel()).findByRole("alert")).toHaveTextContent(/^Файл не найден$/);
        expect(within(decisionPanel()).getByRole("textbox", { name: "Текст документа" })).toHaveValue(`${DECISION_TEXT} Моя правка.`);
        await waitFor(() => expect(within(rightPane()).queryByRole("button", { name: "Открыть: Документ decision.md" })).not.toBeInTheDocument());
      });
    });
  });

  describe("podcast", () => {
    /** Today's moment as the backend writes it, so the card and the player say «сегодня». */
    const todayAt = (time: string) => {
      const now = new Date();
      const day = `${now.getFullYear()}-${String(now.getMonth() + 1).padStart(2, "0")}-${String(now.getDate()).padStart(2, "0")}`;
      return `${day}T${time}:00+02:00`;
    };
    const PODCAST_FILE = "C:\\data\\media\\podcast-2026-12-10-100000.mp3";
    const podcastItem = (path = PODCAST_FILE, time = "10:00"): FeedItem => ({ kind: "podcast", path, at: todayAt(time), chat: null, deletable: true });
    const bar = () => screen.queryByRole("region", { name: "Сейчас играет" });
    const player = () => screen.queryByRole("dialog", { name: "Подкаст" });
    const theAudio = () => {
      const found = document.querySelectorAll("audio");
      expect(found).toHaveLength(1);
      return found[0];
    };

    beforeEach(() => {
      vi.restoreAllMocks();
      mockConvertFileSrc("windows");
    });

    async function openPodcast(user: ReturnType<typeof userEvent.setup>, name = /^Открыть: Подкаст/) {
      const cards = await within(rightPane()).findAllByRole("button", { name });
      await user.click(cards[0]);
      return screen.getByRole("dialog", { name: "Подкаст" });
    }

    it("opens a podcast from the feed in its player, collapses it into the bar under the columns and expands it back (С5м)", async () => {
      const { pause } = stubPlayback();
      mockWindow({ project_feed: () => [podcastItem()] });
      const { user } = await renderShell();

      const dialog = await openPodcast(user);
      expect(within(dialog).getByText(/^Подкаст · сегодня 10:00 ·/)).toBeInTheDocument();
      expect(within(dialog).getByText("Блокнот «LivingDocs»")).toBeInTheDocument();
      const audio = theAudio();
      expect(audio).not.toHaveAttribute("controls");
      await user.click(within(dialog).getByRole("button", { name: "Играть" }));
      audio.currentTime = 192;
      fireEvent(audio, new Event("timeupdate"));

      await user.click(within(dialog).getByRole("button", { name: "Свернуть" }));

      expect(player()).not.toBeInTheDocument();
      expect(bar()).toBeInTheDocument();
      expect(theAudio()).toBe(audio);
      expect(pause).not.toHaveBeenCalled();
      expect(document.querySelector(".shell")).toHaveClass("shell--with-bar");
      await user.type(screen.getByLabelText("Вопрос"), "слушаю и пишу");
      expect(screen.getByLabelText("Вопрос")).toHaveValue("слушаю и пишу");

      await user.click(within(bar()!).getByText("Аудиообзор проекта"));

      expect(within(player()!).getByText("3:12")).toBeInTheDocument();
      expect(theAudio()).toBe(audio);
      expect(bar()).not.toBeInTheDocument();
      expect(document.querySelector(".shell")).not.toHaveClass("shell--with-bar");
    });

    it("marks the playing podcast «▮▮ играет» on its card and with a dot on the folded feed's podcast icon (С5м)", async () => {
      stubPlayback();
      const other = podcastItem("C:\\data\\media\\podcast-2026-12-10-090000.mp3", "09:00");
      mockWindow({ project_feed: () => [podcastItem(), other] });
      const { user } = await renderShell();
      const cards = await within(rightPane()).findAllByRole("listitem");
      expect(within(rightPane()).queryByText("▮▮ играет")).not.toBeInTheDocument();

      await user.click(within(cards[0]).getByRole("button", { name: /^Открыть: Подкаст/ }));
      expect(within(rightPane()).queryByText("▮▮ играет")).not.toBeInTheDocument();
      await user.click(within(player()!).getByRole("button", { name: "Играть" }));

      expect(within(cards[0]).getByText("▮▮ играет")).toBeInTheDocument();
      expect(within(cards[1]).queryByText("▮▮ играет")).not.toBeInTheDocument();

      await user.click(within(player()!).getByRole("button", { name: "Свернуть" }));
      await user.click(screen.getByRole("button", { name: "Свернуть правую панель" }));
      const railPodcast = within(rightPane()).getByRole("button", { name: "Подкаст" });
      expect(railPodcast.querySelector(".rail-playing")).not.toBeNull();
      expect(within(rightPane()).getByRole("button", { name: "Видео" }).querySelector(".rail-playing")).toBeNull();

      await user.click(within(bar()!).getByRole("button", { name: "Пауза" }));
      expect(railPodcast.querySelector(".rail-playing")).toBeNull();
    });

    it("keeps the sound over a folded feed, another chat and a document tab", async () => {
      const { pause } = stubPlayback();
      const at = "2026-12-09T10:00:00+02:00";
      const newer: ChatEntry = { id: "7", title: "Почему ядро на Rust?", created_at: at, last_at: at, archived: false };
      const older: ChatEntry = { ...newer, id: "8", title: "Что такое манифест?", last_at: "2026-12-08T10:00:00+02:00" };
      const decision: FeedItem = { kind: "document", path: "docs/decision.md", at, chat: null, deletable: false };
      mockWindow({
        chats: ({ archived }) => (archived ? [] : [newer, older]),
        project_feed: () => [podcastItem(), decision],
        document_source: ({ path }) => ({ path: path as string, text: "# Решение\n\nБерём Rust.", sha256: "sha" }),
      });
      const { user } = await renderShell();
      const dialog = await openPodcast(user);
      const audio = theAudio();
      await user.click(within(dialog).getByRole("button", { name: "Играть" }));
      await user.click(within(dialog).getByRole("button", { name: "Свернуть" }));

      await user.click(within(rightPane()).getByRole("button", { name: "Открыть: Документ decision.md" }));
      expect(await within(screen.getByRole("main")).findByText("Берём Rust.")).toBeInTheDocument();
      await user.click(await within(leftPane()).findByRole("button", { name: "Что такое манифест?" }));
      await waitFor(() => expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent("Что такое манифест?"));
      await user.click(screen.getByRole("button", { name: "Свернуть правую панель" }));

      expect(theAudio()).toBe(audio);
      expect(pause).not.toHaveBeenCalled();
      expect(within(bar()!).getByRole("button", { name: "Пауза" })).toBeInTheDocument();
    });

    it("stops the sound and drops the bar when another project opens", async () => {
      const { pause } = stubPlayback();
      mockWindow({ get_settings: () => REAL_SETTINGS, "plugin:dialog|open": () => "D:\\Other", project_feed: () => [podcastItem()] });
      const { user } = await renderShell();
      const dialog = await openPodcast(user);
      await user.click(within(dialog).getByRole("button", { name: "Играть" }));
      await user.click(within(dialog).getByRole("button", { name: "Свернуть" }));

      const settings = await openSettings(user);
      await user.click(within(settings).getByRole("tab", { name: "Папка" }));
      await user.click(within(settings).getByRole("button", { name: "Открыть другую папку…" }));

      await waitFor(() => expect(bar()).not.toBeInTheDocument());
      expect(document.querySelector("audio")).toBeNull();
      await waitFor(() => expect(pause).toHaveBeenCalled());
      expect(document.querySelector(".shell")).not.toHaveClass("shell--with-bar");
    });

    it("plays another podcast in place of the first, and stops it on «×» in the bar", async () => {
      const { pause } = stubPlayback();
      const other = podcastItem("C:\\data\\media\\podcast-2026-12-10-090000.mp3", "09:00");
      mockWindow({ project_feed: () => [podcastItem(), other] });
      const { user } = await renderShell();
      const dialog = await openPodcast(user);
      await user.click(within(dialog).getByRole("button", { name: "Играть" }));
      const first = theAudio();
      await user.click(within(dialog).getByRole("button", { name: "Свернуть" }));

      await user.click(within(within(rightPane()).getAllByRole("listitem")[1]).getByRole("button", { name: /^Открыть: Подкаст/ }));

      expect(pause).toHaveBeenCalledTimes(1);
      expect(theAudio()).not.toBe(first);
      expect(theAudio().getAttribute("src")).toContain("podcast-2026-12-10-090000.mp3");
      expect(within(player()!).getByText(/^Подкаст · сегодня 09:00 ·/)).toBeInTheDocument();
      expect(within(player()!).getByRole("button", { name: "Играть" })).toBeInTheDocument();

      await user.click(within(player()!).getByRole("button", { name: "Играть" }));
      await user.click(within(player()!).getByRole("button", { name: "Свернуть" }));
      await user.click(within(bar()!).getByRole("button", { name: "Закрыть плеер" }));

      expect(pause.mock.calls.length).toBeGreaterThanOrEqual(2);
      expect(bar()).not.toBeInTheDocument();
      expect(document.querySelector("audio")).toBeNull();
      expect(within(rightPane()).queryByText("▮▮ играет")).not.toBeInTheDocument();
    });

    it("stops the podcast and drops the bar when its card is deleted in the feed", async () => {
      const { pause } = stubPlayback();
      let gone = false;
      mockWindow({
        project_feed: () => (gone ? [] : [podcastItem()]),
        delete_feed_item: () => {
          gone = true;
          return null;
        },
      });
      const { user } = await renderShell();
      const dialog = await openPodcast(user);
      await user.click(within(dialog).getByRole("button", { name: "Играть" }));
      await user.click(within(dialog).getByRole("button", { name: "Свернуть" }));

      await deleteFromFeed(user, /^Открыть: Подкаст/);

      await waitFor(() => expect(bar()).not.toBeInTheDocument());
      expect(document.querySelector("audio")).toBeNull();
      expect(pause).toHaveBeenCalled();
      expect(document.querySelector(".shell")).not.toHaveClass("shell--with-bar");
    });

    it("keeps the player of a podcast renamed in the feed, on its new file", async () => {
      stubPlayback();
      const RENAMED = "C:\\data\\media\\Обзор.mp3";
      let renamed = false;
      mockWindow({
        project_feed: () => [podcastItem(renamed ? RENAMED : PODCAST_FILE)],
        rename_feed_item: () => {
          renamed = true;
          return RENAMED;
        },
      });
      const { user } = await renderShell();
      const dialog = await openPodcast(user);
      await user.click(within(dialog).getByRole("button", { name: "Свернуть" }));

      await renameInFeed(user, /^Открыть: Подкаст/, "Обзор");

      await waitFor(() => expect(bar()).toBeInTheDocument());
      await user.click(within(bar()!).getByText("Аудиообзор проекта"));
      expect(within(player()!).getByText("Обзор.mp3")).toBeInTheDocument();
    });

    it("tells «Файл не найден» for a podcast deleted behind the app's back, and the feed drops its card (С5и)", async () => {
      stubPlayback();
      let gone = false;
      const calls = mockWindow({ project_feed: () => (gone ? [] : [podcastItem()]) });
      const { user } = await renderShell();
      const dialog = await openPodcast(user);
      const readsBefore = callsOf(calls, "project_feed").length;

      gone = true;
      fireEvent.error(theAudio());

      expect(within(dialog).getByText("Проверяю файл…")).toBeInTheDocument();
      expect(await within(dialog).findByText("Файл не найден")).toBeInTheDocument();
      expect(callsOf(calls, "project_feed").length).toBeGreaterThan(readsBefore);
      await waitFor(() => expect(within(rightPane()).queryByRole("button", { name: /^Открыть: Подкаст/ })).not.toBeInTheDocument());

      await user.click(within(dialog).getByRole("button", { name: "Закрыть" }));
      expect(player()).not.toBeInTheDocument();
      expect(bar()).not.toBeInTheDocument();
    });
  });

  describe("settings", () => {
    it("shows the accounts in the profile and opens the app settings from it", async () => {
      mockWindow();
      const { user } = await renderShell();

      expect(within(leftPane()).getByText("аккаунты подключены")).toBeInTheDocument();
      const settings = await openSettings(user);

      expect(within(settings).getByRole("tab", { name: "Профиль" })).toHaveAttribute("aria-selected", "true");
      expect(within(settings).getByText("me@example.com")).toBeInTheDocument();
    });

    it("says in the profile when an account needs a login", async () => {
      mockWindow({ accounts: () => ({ notebook: { state: "unknown" }, claude_code: { state: "found", version: "2.1.3" } }) });
      await renderShell();

      expect(await within(leftPane()).findByText("нужен вход")).toBeInTheDocument();
    });

    it("switches to the normal mode, saving the whole settings, with no project open until one is picked", async () => {
      const calls = mockWindow();
      const { user } = await renderShell();
      const settings = await openSettings(user);
      await user.click(within(settings).getByRole("tab", { name: "Режим" }));

      await user.click(within(settings).getByRole("radio", { name: /Обычный/ }));

      await waitFor(() => expect(callsOf(calls, "save_settings")).toEqual([{ settings: { ...FAKE_SETTINGS, mode: "normal" } }]));
      expect(await screen.findByRole("button", { name: "Открыть папку проекта…" })).toBeInTheDocument();
      expect(screen.queryByRole("dialog", { name: /Разрешить отправлять проект/ })).not.toBeInTheDocument();
      expect(callsOf(calls, "open_project").every((call) => (call as { root: string }).root === PROJECT)).toBe(true);
    });

    it("opens an own folder from the test mode: the picker first, then the normal mode with the picked project (С2)", async () => {
      const calls = mockWindow({ "plugin:dialog|open": () => "D:\\Other" });
      const { user } = await renderShell();
      const settings = await openSettings(user);
      await user.click(within(settings).getByRole("tab", { name: "Папка" }));

      await user.click(within(settings).getByRole("button", { name: "Открыть свою папку…" }));

      await waitFor(() => expect(callsOf(calls, "save_settings")).toEqual([{ settings: { ...FAKE_SETTINGS, mode: "normal" } }]));
      const order = calls.map((call) => call.cmd).filter((cmd) => cmd === "plugin:dialog|open" || cmd === "save_settings");
      expect(order).toEqual(["plugin:dialog|open", "save_settings"]);
      await waitFor(() => expect(callsOf(calls, "open_project")).toContainEqual({ root: "D:\\Other" }));
      expect(await within(settings).findByRole("region", { name: "Other" })).toHaveTextContent("обычный режим");
      expect(screen.queryByRole("button", { name: "Открыть папку проекта…" })).not.toBeInTheDocument();
    });

    it("stays in the test mode with the test project when the picker is closed with nothing picked (С2а)", async () => {
      const calls = mockWindow({ "plugin:dialog|open": () => null });
      const { user } = await renderShell();
      const settings = await openSettings(user);
      await user.click(within(settings).getByRole("tab", { name: "Папка" }));

      await user.click(within(settings).getByRole("button", { name: "Открыть свою папку…" }));

      await waitFor(() => expect(callsOf(calls, "plugin:dialog|open")).toHaveLength(1));
      expect(callsOf(calls, "save_settings")).toEqual([]);
      expect(within(settings).getByRole("region", { name: "Тестовый проект" })).toHaveTextContent("тестовый режим");
      expect(callsOf(calls, "open_project").every((call) => (call as { root: string }).root === PROJECT)).toBe(true);
    });

    it("opens the test project by itself in the test mode, never the folder it runs from", async () => {
      const calls = mockWindow({ open_test_project: () => "C:\\data\\test-project" });
      render(<Shell />);

      await waitFor(() => expect(callsOf(calls, "open_project")).toContainEqual({ root: "C:\\data\\test-project" }));
      expect(callsOf(calls, "default_project_root")).toEqual([]);
      expect(screen.queryByRole("button", { name: "Открыть папку проекта…" })).not.toBeInTheDocument();
    });

    it("says why the test project did not open and opens it on «Повторить»", async () => {
      let attempts = 0;
      const calls = mockWindow({
        open_test_project: () => {
          attempts += 1;
          if (attempts === 1) throw { kind: "internal", message: "Внутренняя ошибка: тестовый проект не распакован: нет места" };
          return PROJECT;
        },
      });
      const user = userEvent.setup();
      render(<Shell />);

      expect(await screen.findByText("Внутренняя ошибка: тестовый проект не распакован: нет места")).toBeInTheDocument();
      expect(callsOf(calls, "open_project")).toEqual([]);
      await user.click(screen.getByRole("button", { name: "Повторить" }));

      await waitFor(() => expect(callsOf(calls, "open_project")).toContainEqual({ root: PROJECT }));
    });

    it("opens the test project anew after a reset", async () => {
      const calls = mockWindow();
      const { user } = await renderShell();
      const opened = callsOf(calls, "open_project").length;
      const settings = await openSettings(user);
      await user.click(within(settings).getByRole("tab", { name: "Папка" }));

      await user.click(within(settings).getByRole("button", { name: "Сбросить тестовый проект" }));
      await user.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Сбросить" }));

      await waitFor(() => expect(callsOf(calls, "reset_test_project")).toHaveLength(1));
      await waitFor(() => expect(callsOf(calls, "open_project").length).toBeGreaterThan(opened));
    });

    it("after a reset opens the chat the reset project has, never the one it had before", async () => {
      let reset = false;
      const fresh: ChatEntry = { ...FIRST_CHAT, id: "2" };
      const calls = mockWindow({
        reset_test_project: () => {
          reset = true;
          return PROJECT;
        },
        chats: ({ archived }) => (archived || reset ? [] : [FIRST_CHAT]),
        create_chat: () => fresh,
        discussion: ({ chat: id }) => {
          if (reset && id === "1") throw { kind: "internal", message: "Ошибка обсуждения: чата больше нет — возможно, его удалили" };
          return { remarks: [] };
        },
      });
      const { user } = await renderShell();
      const settings = await openSettings(user);
      await user.click(within(settings).getByRole("tab", { name: "Папка" }));

      await user.click(within(settings).getByRole("button", { name: "Сбросить тестовый проект" }));
      await user.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Сбросить" }));

      await waitFor(() => expect(callsOf(calls, "discussion")).toContainEqual({ root: PROJECT, chat: "2" }));
      const afterReset = calls.slice(calls.findIndex((call) => call.cmd === "reset_test_project"));
      expect(callsOf(afterReset, "discussion")).not.toContainEqual({ root: PROJECT, chat: "1" });
      expect(screen.queryByText(/чата больше нет/)).not.toBeInTheDocument();
    });

    it("after a reset shows the reset project's chat even when it takes the old chat's id", async () => {
      let reset = false;
      let created = false;
      const calls = mockWindow({
        reset_test_project: () => {
          reset = true;
          return PROJECT;
        },
        chats: ({ archived }) => (archived || (reset && !created) ? [] : [FIRST_CHAT]),
        create_chat: () => {
          created = true;
          return FIRST_CHAT;
        },
        discussion: () =>
          reset
            ? { remarks: [] }
            : {
                remarks: [
                  { kind: "question", text: "Старый вопрос", citations: [], at: "2026-12-09T10:00:00+02:00" },
                  { kind: "answer", text: "Старый ответ до сброса", citations: [], at: "2026-12-09T10:00:05+02:00" },
                ],
              },
      });
      const { user } = await renderShell();
      expect(await screen.findByText("Старый ответ до сброса")).toBeInTheDocument();
      const settings = await openSettings(user);
      await user.click(within(settings).getByRole("tab", { name: "Папка" }));

      await user.click(within(settings).getByRole("button", { name: "Сбросить тестовый проект" }));
      await user.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Сбросить" }));

      await waitFor(() => expect(callsOf(calls, "create_chat")).not.toEqual([]));
      await waitFor(() => expect(screen.queryByText("Старый ответ до сброса")).not.toBeInTheDocument());
    });

    it("reopens the test project when a reset fails after its files were brought back", async () => {
      let reset = false;
      const calls = mockWindow({
        reset_test_project: () => {
          reset = true;
          throw { kind: "internal", message: "Внутренняя ошибка: данные тестового проекта не удалены: занято" };
        },
        discussion: () =>
          reset
            ? { remarks: [] }
            : {
                remarks: [
                  { kind: "question", text: "Старый вопрос", citations: [], at: "2026-12-09T10:00:00+02:00" },
                  { kind: "answer", text: "Ответ до сброса", citations: [], at: "2026-12-09T10:00:05+02:00" },
                ],
              },
      });
      const { user } = await renderShell();
      expect(await screen.findByText("Ответ до сброса")).toBeInTheDocument();
      const opened = callsOf(calls, "open_project").length;
      const settings = await openSettings(user);
      await user.click(within(settings).getByRole("tab", { name: "Папка" }));

      await user.click(within(settings).getByRole("button", { name: "Сбросить тестовый проект" }));
      await user.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Сбросить" }));

      expect(await within(settings).findByText(/данные тестового проекта не удалены/)).toBeInTheDocument();
      await waitFor(() => expect(callsOf(calls, "open_project").length).toBeGreaterThan(opened));
      await waitFor(() => expect(screen.queryByText("Ответ до сброса")).not.toBeInTheDocument());
    });

    it("keeps the project as it is when a reset is refused as busy", async () => {
      const calls = mockWindow({
        reset_test_project: () => {
          throw { kind: "busy", message: "Блокнот отвечает на вопрос — сбросить тестовый проект можно после неё" };
        },
      });
      const { user } = await renderShell();
      const opened = callsOf(calls, "open_project").length;
      const settings = await openSettings(user);
      await user.click(within(settings).getByRole("tab", { name: "Папка" }));

      await user.click(within(settings).getByRole("button", { name: "Сбросить тестовый проект" }));
      await user.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Сбросить" }));

      expect(await within(settings).findByText(/Блокнот отвечает на вопрос/)).toBeInTheDocument();
      expect(callsOf(calls, "open_project")).toHaveLength(opened);
    });

    it("holds the mode while something runs", async () => {
      mockWindow({ running_operation: () => "Идёт синхронизация" });
      const { user } = await renderShell();
      const settings = await openSettings(user);
      await user.click(within(settings).getByRole("tab", { name: "Режим" }));

      await waitFor(() => expect(within(settings).getByRole("radio", { name: /Обычный/ })).toBeDisabled());
      expect(within(settings).getByText(/Идёт синхронизация/)).toBeInTheDocument();
    });

    it("holds notebook actions until a mode switch is saved", async () => {
      let finishSaving: (value: null) => void = () => {};
      const calls = mockWindow({
        get_settings: () => REAL_SETTINGS,
        save_settings: () => new Promise<null>((resolve) => (finishSaving = resolve)),
      });
      const { user } = await renderShell();
      await user.type(screen.getByLabelText("Вопрос"), "Что такое пакет?");
      const infographic = await screen.findByRole("button", { name: "Инфографика" });
      const settings = await openSettings(user);
      await user.click(within(settings).getByRole("tab", { name: "Режим" }));

      await user.click(within(settings).getByRole("radio", { name: /Тестовый/ }));

      await waitFor(() => expect(callsOf(calls, "save_settings")).toHaveLength(1));
      expect(screen.getByRole("button", { name: "Спросить" })).toBeDisabled();
      expect(infographic).toBeDisabled();
      expect(within(settings).getByRole("radio", { name: /Тестовый/ })).toBeDisabled();

      await act(async () => finishSaving(null));

      await user.type(await screen.findByLabelText("Вопрос"), "Что такое пакет?");
      await waitFor(() => expect(screen.getByRole("button", { name: "Спросить" })).toBeEnabled());
    });

    it("keeps showing the mode in use when saving the choice fails", async () => {
      mockWindow({
        save_settings: () => {
          throw { kind: "internal", message: "Внутренняя ошибка: настройки не сохранены" };
        },
      });
      const { user } = await renderShell();
      const settings = await openSettings(user);
      await user.click(within(settings).getByRole("tab", { name: "Режим" }));

      await user.click(within(settings).getByRole("radio", { name: /Обычный/ }));

      expect(await within(settings).findByText("Внутренняя ошибка: настройки не сохранены")).toBeInTheDocument();
      expect(within(settings).getByRole("radio", { name: /Тестовый/ })).toBeChecked();
      expect(within(settings).getByRole("radio", { name: /Обычный/ })).toBeEnabled();
    });

    it("saves the CLI path once the field loses focus", async () => {
      const calls = mockWindow({ get_settings: (): Settings => REAL_SETTINGS });
      const { user } = await renderShell();
      const settings = await openSettings(user);
      await user.click(within(settings).getByRole("tab", { name: "Режим" }));

      await user.type(within(settings).getByLabelText("Путь к notebooklm"), "C:\\venv\\notebooklm.exe");
      expect(callsOf(calls, "save_settings")).toEqual([]);
      await user.tab();

      await waitFor(() =>
        expect(callsOf(calls, "save_settings")).toEqual([
          { settings: { ...REAL_SETTINGS, notebooklm_path: "C:\\venv\\notebooklm.exe" } },
        ]),
      );
    });

    it("opens another folder through the system picker", async () => {
      const calls = mockWindow({ get_settings: () => REAL_SETTINGS, "plugin:dialog|open": () => "D:\\Other" });
      const { user } = await renderShell();
      const settings = await openSettings(user);
      await user.click(within(settings).getByRole("tab", { name: "Папка" }));

      await user.click(within(settings).getByRole("button", { name: "Открыть другую папку…" }));

      await waitFor(() => expect(callsOf(calls, "open_project")).toContainEqual({ root: "D:\\Other" }));
      expect(within(settings).getByText("D:\\Other")).toBeInTheDocument();
    });

    it("keeps the folder when the picker is closed without choosing", async () => {
      const calls = mockWindow({ get_settings: () => REAL_SETTINGS, "plugin:dialog|open": () => null });
      const { user } = await renderShell();
      const settings = await openSettings(user);
      await user.click(within(settings).getByRole("tab", { name: "Папка" }));

      await user.click(within(settings).getByRole("button", { name: "Открыть другую папку…" }));

      await waitFor(() => expect(callsOf(calls, "plugin:dialog|open")).toHaveLength(1));
      expect(within(settings).getByText(PROJECT)).toBeInTheDocument();
      expect(callsOf(calls, "open_project")).toEqual([{ root: PROJECT }]);
    });

    it("shows why a consent file could not be read", async () => {
      const problem = "Файл .livingdocs.json не читается: expected value at line 1 — отправка не разрешена";
      mockWindow({
        get_settings: () => REAL_SETTINGS,
        get_consent: () => GIVEN,
        get_edit_model_consent: () => ({ allowed: false, answered: true, problem }),
      });
      const { user } = await renderShell();
      const settings = await openSettings(user);
      await user.click(within(settings).getByRole("tab", { name: "Разрешения" }));

      expect(within(settings).getByText(problem)).toBeInTheDocument();
    });
  });
});
