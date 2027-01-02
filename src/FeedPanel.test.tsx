import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { mockConvertFileSrc } from "@tauri-apps/api/mocks";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { CommandError, DocumentView, FeedFolder, FeedItem, MediaFailure, MediaFile, MediaGenerating, ReportComparison } from "./api";
import type { ActionSet, Creating } from "./feedActions";
import { FeedPanel } from "./FeedPanel";
import { Call, callsOf, mockWindow } from "./test-backend";

const ROOT = "D:\\LivingDocs";

const video = (path: string, at: string): FeedItem => ({ kind: "video", path, at, chat: null, deletable: true });
const summary = (path: string, chat: string | null): FeedItem => ({
  kind: "summary",
  path,
  at: "2026-12-09T10:41:00+02:00",
  chat,
  deletable: true,
});
const report: FeedItem = {
  kind: "report",
  path: "docs/mismatches/2026-12-09-0930.md",
  at: "2026-12-09T09:30:00+02:00",
  chat: null,
  deletable: true,
};
const document_: FeedItem = {
  kind: "document",
  path: "docs/decision.md",
  at: "2026-12-09T08:15:00+02:00",
  chat: "1",
  deletable: true,
};
const todayVideo = video("C:\\data\\media\\video-2026-12-09-120000.mp4", "2026-12-09T12:00:00+02:00");
const yesterdayVideo = video("C:\\data\\media\\video-2026-12-08-120000.mp4", "2026-12-08T12:00:00+02:00");
const earlierVideo = video("C:\\data\\media\\video-2026-12-07-090000.mp4", "2026-12-07T09:00:00+02:00");

const infographic = (path: string, at: string): FeedItem => ({ kind: "infographic", path, at, chat: null, deletable: true });
const oldInfographic = infographic("C:\\data\\media\\infographic-2026-12-07-090000.png", "2026-12-07T09:00:00+02:00");
const middleInfographic = infographic("C:\\data\\media\\infographic-2026-12-08-110000.png", "2026-12-08T11:00:00+02:00");
const newInfographic = infographic("C:\\data\\media\\infographic-2026-12-09-110000.png", "2026-12-09T11:00:00+02:00");

const viewOf = (path: string): DocumentView => ({ path, kind: "report", page: null, before: "Текст файла", marked: null, after: "" });

function mockFeed(feed: () => FeedItem[] | Promise<FeedItem[]>, extra: Record<string, (args: Record<string, unknown>) => unknown> = {}): Call[] {
  return mockWindow({ project_feed: feed, ...extra });
}

function renderPanel(props: Partial<Parameters<typeof FeedPanel>[0]> = {}) {
  return render(<FeedPanel root={ROOT} provider="fake" {...props} />);
}

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(new Date("2026-12-09T15:00:00+02:00"));
  mockConvertFileSrc("windows");
});

afterEach(() => {
  vi.useRealTimers();
});

describe("FeedPanel", () => {
  it("groups what was made into «Сегодня» and «Раньше», each card with its kind, name and time", async () => {
    mockFeed(() => [report, summary("docs/summaries/2026-12-09-1041.md", null), yesterdayVideo]);
    renderPanel();

    const today = await screen.findByRole("group", { name: "Сегодня" });
    const earlier = screen.getByRole("group", { name: "Раньше" });

    expect(within(today).getByText("2026-12-09-0930.md")).toBeInTheDocument();
    expect(within(today).getByText("10:41")).toBeInTheDocument();
    expect(within(today).getByText("Сводка")).toBeInTheDocument();
    expect(within(earlier).getByText("Видео")).toBeInTheDocument();
    expect(within(earlier).getByText("08.12 12:00")).toBeInTheDocument();
  });

  it("names media by its file under the kind, the full path in the hint, as documents are named", async () => {
    mockFeed(() => [yesterdayVideo, document_]);
    renderPanel();

    const card = await screen.findByRole("button", { name: "Открыть: Видео video-2026-12-08-120000.mp4" });
    const name = within(card).getByText("video-2026-12-08-120000.mp4");
    expect(name).toHaveClass("feed-card-name");
    expect(name).toHaveAttribute("title", yesterdayVideo.path);
    expect(screen.getByRole("button", { name: "Открыть: Документ decision.md" })).toBeInTheDocument();
  });

  it("leaves an empty group out and tells an empty feed what it will hold", async () => {
    mockFeed(() => [yesterdayVideo]);
    const { unmount } = renderPanel();
    await screen.findByRole("group", { name: "Раньше" });
    expect(screen.queryByRole("group", { name: "Сегодня" })).not.toBeInTheDocument();
    unmount();

    mockFeed(() => []);
    renderPanel();
    expect(await screen.findByText("Здесь появится всё, что вы создадите.")).toBeInTheDocument();
  });

  it("keeps both videos of two days in the feed (С5а)", async () => {
    mockFeed(() => [todayVideo, yesterdayVideo, earlierVideo]);
    renderPanel();

    expect(await screen.findAllByRole("button", { name: /^Открыть: Видео/ })).toHaveLength(3);
  });

  it("shows a failed read as an alert without falling over", async () => {
    mockFeed(() => Promise.reject({ kind: "internal", message: "Диск недоступен" } satisfies CommandError));
    renderPanel();

    expect(await screen.findByRole("alert")).toHaveTextContent("Диск недоступен");
  });

  it("drops a card that is gone from the next answer without an error (С7)", async () => {
    let items = [report, summary("docs/summaries/2026-12-09-1041.md", null)];
    mockFeed(() => items);
    const { rerender } = renderPanel({ refresh: 0 });
    expect(await screen.findByText("2026-12-09-1041.md")).toBeInTheDocument();

    items = [report];
    rerender(<FeedPanel root={ROOT} provider="fake" refresh={1} />);

    await vi.waitFor(() => expect(screen.queryByText("2026-12-09-1041.md")).not.toBeInTheDocument());
    expect(screen.getByText("2026-12-09-0930.md")).toBeInTheDocument();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  describe("the card's menu", () => {
    const SUMMARY_CARD = "Открыть: Сводка 2026-12-09-1041.md";

    it("opens on a right click with «Показать в папке» and «Удалить», the first in focus, and leaves no bin on the card", async () => {
      mockFeed(() => [summary("docs/summaries/2026-12-09-1041.md", "1")]);
      renderPanel();

      const card = await screen.findByRole("button", { name: SUMMARY_CARD });
      expect(screen.queryByRole("button", { name: "Удалить" })).not.toBeInTheDocument();
      fireEvent.contextMenu(card, { clientX: 120, clientY: 80 });

      const menu = screen.getByRole("menu", { name: "Действия с карточкой" });
      expect(within(menu).getAllByRole("menuitem").map((item) => item.textContent)).toEqual([
        "Показать в папке",
        "Переименовать",
        "Удалить",
      ]);
      expect(within(menu).getByRole("menuitem", { name: "Показать в папке" })).toHaveFocus();
    });

    it("opens from the keyboard, walks with the arrows and closes on Escape back to the card", async () => {
      mockFeed(() => [summary("docs/summaries/2026-12-09-1041.md", "1")]);
      const user = userEvent.setup();
      renderPanel();
      const card = await screen.findByRole("button", { name: SUMMARY_CARD });

      card.focus();
      await user.keyboard("{Shift>}{F10}{/Shift}");
      expect(screen.getByRole("menuitem", { name: "Показать в папке" })).toHaveFocus();
      await user.keyboard("{ArrowDown}");
      expect(screen.getByRole("menuitem", { name: "Переименовать" })).toHaveFocus();
      await user.keyboard("{ArrowDown}");
      expect(screen.getByRole("menuitem", { name: "Удалить" })).toHaveFocus();
      await user.keyboard("{ArrowDown}");
      expect(screen.getByRole("menuitem", { name: "Показать в папке" })).toHaveFocus();
      await user.keyboard("{Escape}");
      expect(screen.queryByRole("menu")).not.toBeInTheDocument();
      expect(card).toHaveFocus();

      await user.keyboard("{ContextMenu}");
      expect(screen.getByRole("menu", { name: "Действия с карточкой" })).toBeInTheDocument();
    });

    it("closes on a click outside", async () => {
      mockFeed(() => [summary("docs/summaries/2026-12-09-1041.md", "1")]);
      const user = userEvent.setup();
      renderPanel();
      fireEvent.contextMenu(await screen.findByRole("button", { name: SUMMARY_CARD }));
      expect(screen.getByRole("menu", { name: "Действия с карточкой" })).toBeInTheDocument();

      await user.click(screen.getByRole("group", { name: "Сегодня" }));

      expect(screen.queryByRole("menu")).not.toBeInTheDocument();
    });

    it("keeps its Escape to itself: an open summary stays open", async () => {
      mockFeed(() => [summary("docs/summaries/2026-12-09-1041.md", "1"), report], {
        open_created: ({ path }) => viewOf(path as string),
      });
      const user = userEvent.setup();
      renderPanel();
      await user.click(await screen.findByRole("button", { name: SUMMARY_CARD }));
      await screen.findByRole("dialog", { name: "Сводка" });

      fireEvent.contextMenu(screen.getByRole("button", { name: "Открыть: Сверка 2026-12-09-0930.md" }));
      await user.keyboard("{Escape}");

      expect(screen.queryByRole("menu")).not.toBeInTheDocument();
      expect(screen.getByRole("dialog", { name: "Сводка" })).toBeInTheDocument();
    });

    it("turns away the window's own menu over its items", async () => {
      mockFeed(() => [summary("docs/summaries/2026-12-09-1041.md", "1")]);
      renderPanel();
      fireEvent.contextMenu(await screen.findByRole("button", { name: SUMMARY_CARD }));

      const shown = fireEvent.contextMenu(screen.getByRole("menuitem", { name: "Показать в папке" }));

      expect(shown).toBe(false);
    });

    it("has no «Удалить» for what the app may not delete", async () => {
      mockFeed(() => [{ ...report, deletable: false }]);
      renderPanel();

      fireEvent.contextMenu(await screen.findByRole("button", { name: "Открыть: Сверка 2026-12-09-0930.md" }));

      expect(screen.getAllByRole("menuitem").map((item) => item.textContent)).toEqual(["Показать в папке", "Переименовать"]);
    });
  });

  describe("deleting", () => {
    async function chooseDelete(card: string) {
      fireEvent.contextMenu(await screen.findByRole("button", { name: card }));
      fireEvent.click(screen.getByRole("menuitem", { name: "Удалить" }));
      return screen.findByRole("alertdialog");
    }

    it("names the file, its path and size, then deletes it and reads the feed again", async () => {
      let items: FeedItem[] = [{ ...summary("docs/summaries/2026-12-09-1041.md", "1"), size: 1_468_006 }];
      const calls = mockFeed(() => items, {
        delete_feed_item: () => {
          items = [];
          return null;
        },
      });
      const user = userEvent.setup();
      renderPanel();

      const dialog = await chooseDelete("Открыть: Сводка 2026-12-09-1041.md");
      expect(dialog).toHaveAccessibleName("Удалить «2026-12-09-1041.md»?");
      expect(dialog).toHaveTextContent("Файл docs/summaries/2026-12-09-1041.md (1,4 МБ) удалится с диска. Отменить нельзя.");
      expect(dialog).not.toHaveTextContent("Claude Code");
      expect(callsOf(calls, "delete_feed_item")).toHaveLength(0);

      await user.click(within(dialog).getByRole("button", { name: "Удалить" }));

      await vi.waitFor(() => expect(screen.queryByText("2026-12-09-1041.md")).not.toBeInTheDocument());
      expect(callsOf(calls, "delete_feed_item")).toEqual([
        { root: ROOT, kind: "summary", path: "docs/summaries/2026-12-09-1041.md" },
      ]);
      expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument();
    });

    it("leaves the size out when the feed could not read it", async () => {
      mockFeed(() => [todayVideo]);
      renderPanel();

      const dialog = await chooseDelete("Открыть: Видео video-2026-12-09-120000.mp4");

      expect(dialog).toHaveAccessibleName("Удалить «video-2026-12-09-120000.mp4»?");
      expect(dialog).toHaveTextContent("Файл C:\\data\\media\\video-2026-12-09-120000.mp4 удалится с диска. Отменить нельзя.");
    });

    it("warns that a document is part of the project, and deletes it", async () => {
      const calls = mockFeed(() => [{ ...document_, size: 980 * 1024 }], { delete_feed_item: () => null });
      const user = userEvent.setup();
      renderPanel();

      const dialog = await chooseDelete("Открыть: Документ decision.md");
      expect(dialog).toHaveTextContent("Файл docs/decision.md (980 КБ) удалится с диска. Отменить нельзя.");
      expect(dialog).toHaveTextContent("Документ — часть проекта: Claude Code и git увидят удаление.");
      await user.click(within(dialog).getByRole("button", { name: "Удалить" }));

      await vi.waitFor(() => expect(callsOf(calls, "delete_feed_item")).toEqual([{ root: ROOT, kind: "document", path: "docs/decision.md" }]));
    });

    it("does not delete when the person cancels, and gives focus back to the card", async () => {
      const calls = mockFeed(() => [report]);
      const user = userEvent.setup();
      renderPanel();

      await chooseDelete("Открыть: Сверка 2026-12-09-0930.md");
      await user.click(screen.getByRole("button", { name: "Отмена" }));

      expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument();
      expect(callsOf(calls, "delete_feed_item")).toHaveLength(0);
      expect(screen.getByRole("button", { name: "Открыть: Сверка 2026-12-09-0930.md" })).toHaveFocus();
    });

    it("shows a refused delete as an alert", async () => {
      mockFeed(() => [report], {
        delete_feed_item: () => Promise.reject({ kind: "internal", message: "Файл занят" } satisfies CommandError),
      });
      const user = userEvent.setup();
      renderPanel();

      const dialog = await chooseDelete("Открыть: Сверка 2026-12-09-0930.md");
      await user.click(within(dialog).getByRole("button", { name: "Удалить" }));

      expect(await screen.findByRole("alert")).toHaveTextContent("Файл занят");
    });
  });

  describe("renaming", () => {
    const podcast: FeedItem = {
      kind: "podcast",
      path: "C:\\data\\media\\podcast-2026-12-09-120000.m4a",
      at: "2026-12-09T12:00:00+02:00",
      chat: null,
      deletable: true,
    };
    const PODCAST_CARD = "Открыть: Подкаст podcast-2026-12-09-120000.m4a";

    async function chooseRename(card: string) {
      fireEvent.contextMenu(await screen.findByRole("button", { name: card }));
      fireEvent.click(screen.getByRole("menuitem", { name: "Переименовать" }));
      return screen.findByRole("dialog", { name: /^Переименовать/ });
    }

    it("opens with the name without its extension and tells which file is renamed as the name is typed", async () => {
      mockFeed(() => [podcast]);
      const user = userEvent.setup();
      renderPanel();

      const dialog = await chooseRename(PODCAST_CARD);

      expect(dialog).toHaveAccessibleName("Переименовать подкаст");
      const field = within(dialog).getByRole("textbox", { name: "Название" });
      expect(field).toHaveValue("podcast-2026-12-09-120000");
      expect(field).toHaveFocus();
      expect(dialog).toHaveTextContent("Файл переименуется: C:\\data\\media\\podcast-2026-12-09-120000.m4a");
      await user.clear(field);
      await user.type(field, "Обзор проекта");
      expect(dialog).toHaveTextContent("Файл переименуется: C:\\data\\media\\Обзор проекта.m4a");
    });

    it("names each kind in the title", async () => {
      mockFeed(() => [summary("docs/summaries/2026-12-09-1041.md", "1"), report, document_]);
      renderPanel();

      for (const [card, title] of [
        ["Открыть: Сводка 2026-12-09-1041.md", "Переименовать сводку"],
        ["Открыть: Сверка 2026-12-09-0930.md", "Переименовать сверку"],
        ["Открыть: Документ decision.md", "Переименовать документ"],
      ]) {
        const dialog = await chooseRename(card);
        expect(dialog).toHaveAccessibleName(title);
        fireEvent.keyDown(dialog, { key: "Escape" });
      }
    });

    it("renames on Enter, tells the window the new path and reads the feed again", async () => {
      const renamedPath = "C:\\data\\media\\Обзор.m4a";
      let items: FeedItem[] = [podcast];
      const calls = mockFeed(() => items, {
        rename_feed_item: () => {
          items = [{ ...podcast, path: renamedPath }];
          return renamedPath;
        },
      });
      const renamed = vi.fn();
      const user = userEvent.setup();
      renderPanel({ onRenamed: renamed });

      const dialog = await chooseRename(PODCAST_CARD);
      const field = within(dialog).getByRole("textbox", { name: "Название" });
      await user.clear(field);
      await user.type(field, "Обзор{Enter}");

      await vi.waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
      expect(callsOf(calls, "rename_feed_item")).toEqual([{ root: ROOT, kind: "podcast", path: podcast.path, name: "Обзор" }]);
      expect(renamed).toHaveBeenCalledWith(podcast, renamedPath);
      expect(await screen.findByRole("button", { name: "Открыть: Подкаст Обзор.m4a" })).toBeInTheDocument();
    });

    it("keeps the dialog and the name typed when the name is refused, the reason in it", async () => {
      const calls = mockFeed(() => [podcast], {
        rename_feed_item: () =>
          Promise.reject({ kind: "refused", message: "В C:\\data\\media уже есть «Обзор» — выберите другое" } satisfies CommandError),
      });
      const user = userEvent.setup();
      renderPanel();

      const dialog = await chooseRename(PODCAST_CARD);
      const field = within(dialog).getByRole("textbox", { name: "Название" });
      await user.clear(field);
      await user.type(field, "Обзор");
      await user.click(within(dialog).getByRole("button", { name: "Переименовать" }));

      expect(await within(dialog).findByRole("alert")).toHaveTextContent("В C:\\data\\media уже есть «Обзор» — выберите другое");
      expect(field).toHaveValue("Обзор");
      expect(field).toHaveAttribute("aria-invalid", "true");
      expect(callsOf(calls, "rename_feed_item")).toHaveLength(1);
    });

    it("cancels on Escape without renaming, and gives focus back to the card", async () => {
      const calls = mockFeed(() => [podcast]);
      const user = userEvent.setup();
      renderPanel();

      const dialog = await chooseRename(PODCAST_CARD);
      await user.type(within(dialog).getByRole("textbox", { name: "Название" }), "x");
      await user.keyboard("{Escape}");

      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
      expect(callsOf(calls, "rename_feed_item")).toHaveLength(0);
      expect(screen.getByRole("button", { name: PODCAST_CARD })).toHaveFocus();
    });

    it("asks to save a document's unsaved edit first and does not rename it", async () => {
      const calls = mockFeed(() => [document_]);
      const user = userEvent.setup();
      renderPanel({ unsavedDocuments: [document_.path] });

      const dialog = await chooseRename("Открыть: Документ decision.md");

      expect(dialog).toHaveTextContent("Сохраните правку документа, прежде чем переименовать");
      expect(within(dialog).getByRole("button", { name: "Переименовать" })).toBeDisabled();
      await user.type(within(dialog).getByRole("textbox", { name: "Название" }), "{Enter}");
      expect(callsOf(calls, "rename_feed_item")).toHaveLength(0);
    });
  });

  describe("the folder", () => {
    const FOLDER: FeedFolder = {
      path: "D:\\LivingDocs\\docs\\summaries",
      files: [
        { name: "2026-12-08-0900.md", size: 2048 },
        { name: "2026-12-09-1041.md", size: 1_468_006 },
        { name: "locked.md" },
      ],
    };

    it("shows the folder's path and files with sizes, the card's own marked", async () => {
      const calls = mockFeed(() => [summary("docs/summaries/2026-12-09-1041.md", "1")], { feed_folder: () => FOLDER });
      renderPanel();

      fireEvent.contextMenu(await screen.findByRole("button", { name: "Открыть: Сводка 2026-12-09-1041.md" }));
      fireEvent.click(screen.getByRole("menuitem", { name: "Показать в папке" }));

      const folder = await screen.findByRole("dialog", { name: "Папка" });
      expect(folder).toHaveTextContent("D:\\LivingDocs\\docs\\summaries");
      const rows = within(folder).getAllByRole("listitem");
      expect(rows.map((row) => row.textContent)).toEqual(["2026-12-08-0900.md2,0 КБ", "2026-12-09-1041.md1,4 МБ", "locked.md"]);
      expect(rows[1]).toHaveAttribute("aria-current", "true");
      expect(rows[0]).not.toHaveAttribute("aria-current");
      expect(callsOf(calls, "feed_folder")).toEqual([{ root: ROOT, kind: "summary", path: "docs/summaries/2026-12-09-1041.md" }]);
    });

    it("closes on Escape back to the card, and on a click outside", async () => {
      mockFeed(() => [summary("docs/summaries/2026-12-09-1041.md", "1")], { feed_folder: () => FOLDER });
      const user = userEvent.setup();
      renderPanel();
      const card = await screen.findByRole("button", { name: "Открыть: Сводка 2026-12-09-1041.md" });

      fireEvent.contextMenu(card);
      await user.click(screen.getByRole("menuitem", { name: "Показать в папке" }));
      await screen.findByRole("dialog", { name: "Папка" });
      await user.keyboard("{Escape}");
      expect(screen.queryByRole("dialog", { name: "Папка" })).not.toBeInTheDocument();
      expect(card).toHaveFocus();

      fireEvent.contextMenu(card);
      await user.click(screen.getByRole("menuitem", { name: "Показать в папке" }));
      await screen.findByRole("dialog", { name: "Папка" });
      await user.click(screen.getByRole("group", { name: "Сегодня" }));
      expect(screen.queryByRole("dialog", { name: "Папка" })).not.toBeInTheDocument();
    });

    it("keeps Escape from an open summary", async () => {
      mockFeed(() => [summary("docs/summaries/2026-12-09-1041.md", "1"), report], {
        open_created: ({ path }) => viewOf(path as string),
        feed_folder: () => FOLDER,
      });
      const user = userEvent.setup();
      renderPanel();
      await user.click(await screen.findByRole("button", { name: "Открыть: Сводка 2026-12-09-1041.md" }));
      await screen.findByRole("dialog", { name: "Сводка" });

      fireEvent.contextMenu(screen.getByRole("button", { name: "Открыть: Сверка 2026-12-09-0930.md" }));
      await user.click(screen.getByRole("menuitem", { name: "Показать в папке" }));
      await screen.findByRole("dialog", { name: "Папка" });
      await user.keyboard("{Escape}");

      expect(screen.queryByRole("dialog", { name: "Папка" })).not.toBeInTheDocument();
      expect(screen.getByRole("dialog", { name: "Сводка" })).toBeInTheDocument();
    });

    it("drops a failure of a folder already closed", async () => {
      let refuse: (error: CommandError) => void = () => {};
      mockFeed(() => [report], {
        feed_folder: () =>
          new Promise((_, reject) => {
            refuse = reject;
          }),
      });
      const user = userEvent.setup();
      renderPanel();
      fireEvent.contextMenu(await screen.findByRole("button", { name: "Открыть: Сверка 2026-12-09-0930.md" }));
      await user.click(screen.getByRole("menuitem", { name: "Показать в папке" }));
      await screen.findByRole("dialog", { name: "Папка" });
      await user.keyboard("{Escape}");

      await act(async () => refuse({ kind: "refused", message: "Этого нет в ленте проекта" }));

      expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    });

    it("shows a refused folder as an alert", async () => {
      mockFeed(() => [report], {
        feed_folder: () => Promise.reject({ kind: "refused", message: "Этого нет в ленте проекта" } satisfies CommandError),
      });
      renderPanel();

      fireEvent.contextMenu(await screen.findByRole("button", { name: "Открыть: Сверка 2026-12-09-0930.md" }));
      fireEvent.click(screen.getByRole("menuitem", { name: "Показать в папке" }));

      expect(await screen.findByRole("alert")).toHaveTextContent("Этого нет в ленте проекта");
    });
  });

  describe("the summary panel", () => {
    const SUMMARY_FILE = "docs/summaries/2026-12-09-1041.md";
    const SUMMARY_TEXT = "# Сводка проекта\n\n- Составлена: 09.12.2026 10:41\n\nПроект **синхронизирует** знания.";
    const summaryView = (path: string): DocumentView => ({ path, kind: "report", page: null, before: SUMMARY_TEXT, marked: null, after: "" });

    it("slides the summary's file out over the feed instead of leaving the open chat (С5д)", async () => {
      const calls = mockFeed(() => [summary(SUMMARY_FILE, "7")], { open_created: ({ path }) => summaryView(path as string) });
      const user = userEvent.setup();
      renderPanel();

      await user.click(await screen.findByRole("button", { name: /^Открыть: Сводка/ }));

      const panel = await screen.findByRole("dialog", { name: "Сводка" });
      expect(within(panel).getByText("Сводка · сегодня 10:41")).toBeInTheDocument();
      expect(within(panel).getByText(SUMMARY_FILE)).toBeInTheDocument();
      expect(await within(panel).findByRole("heading", { name: "Сводка проекта" })).toBeInTheDocument();
      expect(within(panel).getByRole("listitem")).toHaveTextContent("Составлена: 09.12.2026 10:41");
      expect(within(panel).getByText("синхронизирует").tagName).toBe("STRONG");
      expect(within(panel).queryByRole("button", { name: "Открыть чат" })).not.toBeInTheDocument();
      expect(callsOf(calls, "open_created")).toEqual([{ root: ROOT, kind: "summary", path: SUMMARY_FILE }]);
    });

    async function openPanel(chat: string | null, props: Partial<Parameters<typeof FeedPanel>[0]> = {}) {
      mockFeed(() => [summary(SUMMARY_FILE, chat)], { open_created: ({ path }) => summaryView(path as string) });
      const user = userEvent.setup();
      renderPanel(props);
      await user.click(await screen.findByRole("button", { name: /^Открыть: Сводка/ }));
      const panel = await screen.findByRole("dialog", { name: "Сводка" });
      await within(panel).findByRole("heading", { name: "Сводка проекта" });
      return { user, panel };
    }

    it("puts the next steps first, the other sections folded with the number of their points (С5)", async () => {
      const text =
        "# Сводка проекта\n\n- Составлена: 2026-12-09 10:41 +02:00\n\n## Что просили\n\n- Скидку 10%.\n- Доставки нет.\n\n## Что расходится\n\n- Скидка.\n\n" +
        "## Что дальше\n\n1. Согласовать скидку. Слои говорят разное.\n2. Добавить оплату картой. Её ждут.\n";
      mockFeed(() => [summary(SUMMARY_FILE, null)], { open_created: ({ path }) => ({ ...summaryView(path as string), before: text }) });
      const user = userEvent.setup();
      renderPanel();

      await user.click(await screen.findByRole("button", { name: /^Открыть: Сводка/ }));

      const panel = await screen.findByRole("dialog", { name: "Сводка" });
      const steps = within(await within(panel).findByRole("list", { name: "Что дальше" })).getAllByRole("listitem");
      expect(steps.map((step) => step.textContent)).toEqual([
        "1Согласовать скидкуСлои говорят разное.Обсудить",
        "2Добавить оплату картойЕё ждут.Обсудить",
      ]);
      expect(within(panel).getByText("сводка, сегодня 10:41")).toBeInTheDocument();
      const sections = [...panel.querySelectorAll("details")];
      expect(sections.map((section) => section.querySelector("summary")!.textContent)).toEqual(["Что расходится1", "Что просили2"]);
      expect(sections.every((section) => !section.open)).toBe(true);
    });

    it("shows all of the next steps' section: what stands over the steps, between them and under them", async () => {
      const text =
        "# Сводка проекта\n\n## Что дальше\n\nГлавное — сроки.\n\n1. Запустите:\n\n```\nnpm test\n```\n\n2. Проверьте.\n\n" +
        "### Потом\n\n3. Соберите.\n\n### Что решить\n\n- Нужна ли оплата картой.\n";
      mockFeed(() => [summary(SUMMARY_FILE, null)], { open_created: ({ path }) => ({ ...summaryView(path as string), before: text }) });
      const onDiscuss = vi.fn();
      const user = userEvent.setup();
      renderPanel({ onDiscuss });

      await user.click(await screen.findByRole("button", { name: /^Открыть: Сводка/ }));

      const panel = await screen.findByRole("dialog", { name: "Сводка" });
      const list = await within(panel).findByRole("list", { name: "Что дальше" });
      expect([...list.children].map((step) => step.textContent)).toEqual([
        "1Запуститеnpm testОбсудить",
        "2ПроверьтеОбсудить",
        "Потом3СоберитеОбсудить",
      ]);
      const over = within(panel).getByText("Главное — сроки.");
      const under = within(panel).getByRole("heading", { name: "Что решить" });
      expect(over.compareDocumentPosition(list) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
      expect(list.compareDocumentPosition(under) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
      expect(within(panel).getByText("Нужна ли оплата картой.")).toBeVisible();
      expect(within(panel).getAllByRole("button", { name: /^Обсудить/ })).toHaveLength(3);

      await user.click(within(panel).getByRole("button", { name: "Обсудить: Запустите" }));

      expect(onDiscuss).toHaveBeenCalledWith({ kind: "step", title: "Запустите", text: "```\nnpm test\n```" });
    });

    it("attaches a step to the chat's question on «Обсудить» and steps aside (С5)", async () => {
      const text = "# Сводка проекта\n\n## Что дальше\n\n1. Согласовать скидку. Слои говорят разное.\n";
      mockFeed(() => [summary(SUMMARY_FILE, null)], { open_created: ({ path }) => ({ ...summaryView(path as string), before: text }) });
      const onDiscuss = vi.fn();
      const user = userEvent.setup();
      renderPanel({ onDiscuss });
      await user.click(await screen.findByRole("button", { name: /^Открыть: Сводка/ }));

      await user.click(await screen.findByRole("button", { name: "Обсудить: Согласовать скидку" }));

      expect(onDiscuss).toHaveBeenCalledWith({ kind: "step", title: "Согласовать скидку", text: "Слои говорят разное." });
      expect(screen.queryByRole("dialog", { name: "Сводка" })).not.toBeInTheDocument();
    });

    it("asks the window to show the summary's file in the tree", async () => {
      const onShowFile = vi.fn();
      const { user, panel } = await openPanel("7", { onShowFile });

      await user.click(within(panel).getByRole("button", { name: "Показать в дереве" }));

      expect(onShowFile).toHaveBeenCalledWith(SUMMARY_FILE);
    });

    it("follows its summary renamed from the card's menu while it is open", async () => {
      const RENAMED = "docs/summaries/Итоги.md";
      let items = [summary(SUMMARY_FILE, "7")];
      mockFeed(() => items, {
        open_created: ({ path }) => summaryView(path as string),
        rename_feed_item: () => {
          items = [summary(RENAMED, "7")];
          return RENAMED;
        },
      });
      const onShowFile = vi.fn();
      const user = userEvent.setup();
      renderPanel({ onShowFile });
      await user.click(await screen.findByRole("button", { name: /^Открыть: Сводка/ }));
      const panel = await screen.findByRole("dialog", { name: "Сводка" });

      fireEvent.contextMenu(screen.getByRole("button", { name: /^Открыть: Сводка/ }));
      fireEvent.click(screen.getByRole("menuitem", { name: "Переименовать" }));
      const field = within(screen.getByRole("dialog", { name: "Переименовать сводку" })).getByRole("textbox", { name: "Название" });
      await user.clear(field);
      await user.type(field, "Итоги{Enter}");

      expect(await within(panel).findByText(RENAMED)).toBeInTheDocument();
      await user.click(within(panel).getByRole("button", { name: "Показать в дереве" }));
      expect(onShowFile).toHaveBeenCalledWith(RENAMED);
    });

    it("opens the summary the window asks for, again when asked again (С1б)", async () => {
      const calls = mockFeed(() => [], { open_created: ({ path }) => summaryView(path as string) });
      const user = userEvent.setup();
      const asked = { path: SUMMARY_FILE, at: "2026-12-09T10:41:00+02:00" };
      const { rerender } = renderPanel({ summaryRequest: { ...asked, id: 1 } });

      const panel = await screen.findByRole("dialog", { name: "Сводка" });
      expect(within(panel).getByText("Сводка · сегодня 10:41")).toBeInTheDocument();
      expect(callsOf(calls, "open_created")).toEqual([{ root: ROOT, kind: "summary", path: SUMMARY_FILE }]);

      await user.click(within(panel).getByRole("button", { name: "Закрыть" }));
      rerender(<FeedPanel root={ROOT} provider="fake" summaryRequest={{ ...asked, id: 2 }} />);
      expect(await screen.findByRole("dialog", { name: "Сводка" })).toBeInTheDocument();
    });

    const unread: CommandError = { kind: "refused", message: `${SUMMARY_FILE} не прочитан: файл не найден` };

    it("tells the file is gone and drops its card when it was deleted past the app (С5и)", async () => {
      let items = [summary(SUMMARY_FILE, "7")];
      mockFeed(() => items, {
        open_created: () => {
          items = [];
          return Promise.reject(unread);
        },
      });
      const user = userEvent.setup();
      renderPanel();

      await user.click(await screen.findByRole("button", { name: /^Открыть: Сводка/ }));

      const panel = await screen.findByRole("dialog", { name: "Сводка" });
      expect(await within(panel).findByText("Файл сводки не найден")).toBeInTheDocument();
      expect(screen.queryByRole("button", { name: /^Открыть: Сводка/ })).not.toBeInTheDocument();
    });

    it("shows a refusal as it is while the feed still holds the summary", async () => {
      const calls = mockFeed(() => [summary(SUMMARY_FILE, "7")], { open_created: () => Promise.reject(unread) });
      const user = userEvent.setup();
      renderPanel();

      await user.click(await screen.findByRole("button", { name: /^Открыть: Сводка/ }));

      const panel = await screen.findByRole("dialog", { name: "Сводка" });
      await vi.waitFor(() => expect(callsOf(calls, "project_feed")).toHaveLength(2));
      expect(await within(panel).findByRole("alert")).toHaveTextContent(unread.message);
      expect(within(panel).queryByText("Файл сводки не найден")).not.toBeInTheDocument();
    });

    it("shows the refusal when the feed cannot be read again either", async () => {
      let feedReads = 0;
      mockFeed(
        () => {
          feedReads += 1;
          return feedReads === 1 ? [summary(SUMMARY_FILE, "7")] : Promise.reject({ kind: "internal", message: "Диск недоступен" } satisfies CommandError);
        },
        { open_created: () => Promise.reject(unread) },
      );
      const user = userEvent.setup();
      renderPanel();

      await user.click(await screen.findByRole("button", { name: /^Открыть: Сводка/ }));

      const panel = await screen.findByRole("dialog", { name: "Сводка" });
      expect(await within(panel).findByRole("alert")).toHaveTextContent(unread.message);
    });

    it("closes when another project folder is chosen", async () => {
      mockFeed(() => [summary(SUMMARY_FILE, "7")], { open_created: ({ path }) => summaryView(path as string) });
      const user = userEvent.setup();
      const { rerender } = renderPanel();
      await user.click(await screen.findByRole("button", { name: /^Открыть: Сводка/ }));
      await screen.findByRole("dialog", { name: "Сводка" });

      rerender(<FeedPanel root={"D:\\Other"} provider="fake" />);

      expect(screen.queryByRole("dialog", { name: "Сводка" })).not.toBeInTheDocument();
    });

    it("closes on «×» and on Esc", async () => {
      const { user, panel } = await openPanel("7");

      await user.click(within(panel).getByRole("button", { name: "Закрыть" }));
      expect(screen.queryByRole("dialog", { name: "Сводка" })).not.toBeInTheDocument();

      await user.click(screen.getByRole("button", { name: /^Открыть: Сводка/ }));
      await screen.findByRole("dialog", { name: "Сводка" });
      await user.keyboard("{Escape}");
      expect(screen.queryByRole("dialog", { name: "Сводка" })).not.toBeInTheDocument();
    });
  });

  describe("opening a card", () => {
    const clean: ReportComparison = {
      path: report.path,
      report: {
        started_at: "2026-12-09T09:30:00+02:00",
        commit: "abc1234def5678",
        pairs: [{ left: "client", right: "tech_docs", state: "no_mismatches" }],
      },
      files: [],
      places_now: [[]],
      mismatches: [],
    };

    it("opens a report in the window «Сверка», not in the document reader (С2)", async () => {
      const calls = mockFeed(() => [report], { compare_report: () => clean });
      const user = userEvent.setup();
      renderPanel();

      await user.click(await screen.findByRole("button", { name: /^Открыть: Сверка/ }));

      const view = await screen.findByRole("dialog", { name: "Сверка" });
      expect(await within(view).findByText("Несоответствий не найдено")).toBeInTheDocument();
      expect(within(view).getByText("сегодня 09:30")).toHaveAttribute("title", "коммит abc1234");
      expect(callsOf(calls, "compare_report")).toEqual([{ root: ROOT, path: report.path, chat: null }]);
      expect(callsOf(calls, "open_created")).toEqual([]);

      await user.click(within(view).getByRole("button", { name: "Закрыть" }));
      expect(screen.queryByRole("dialog", { name: "Сверка" })).not.toBeInTheDocument();
    });

    it("tells «Файл не найден» for a report deleted past the app, and the feed reads again without its card (С1б, С5и)", async () => {
      let items = [report];
      mockFeed(() => items, {
        compare_report: () => {
          items = [];
          return Promise.reject({ kind: "internal", message: `Отчёт ${report.path} не прочитан` } satisfies CommandError);
        },
      });
      const user = userEvent.setup();
      renderPanel();

      await user.click(await screen.findByRole("button", { name: /^Открыть: Сверка/ }));

      const view = await screen.findByRole("dialog", { name: "Сверка" });
      expect(await within(view).findByText("Файл не найден")).toBeInTheDocument();
      expect(screen.queryByRole("button", { name: /^Открыть: Сверка/ })).not.toBeInTheDocument();
    });

    it("hands a document to the window to open as a tab, with no dialog of its own (С5е)", async () => {
      const calls = mockFeed(() => [document_], { open_file: ({ path }) => viewOf(path as string) });
      const onOpenDocument = vi.fn();
      const user = userEvent.setup();
      renderPanel({ onOpenDocument });

      await user.click(await screen.findByRole("button", { name: /^Открыть: Документ/ }));

      expect(onOpenDocument).toHaveBeenCalledWith("docs/decision.md");
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
      expect(callsOf(calls, "open_file")).toEqual([]);
    });

    it("opens an infographic over the window, switching to its natural size on a click; Escape and «Закрыть» close it", async () => {
      mockFeed(() => [newInfographic]);
      const user = userEvent.setup();
      renderPanel();
      const card = await screen.findByRole("button", { name: /^Открыть: Инфографика/ });

      await user.click(card);

      const dialog = screen.getByRole("dialog", { name: "Инфографика" });
      const image = within(dialog).getByRole("img", { name: "Инфографика" });
      expect(image.getAttribute("src")).toContain("infographic-2026-12-09-110000.png");
      await user.click(image);
      expect(image.parentElement).toHaveClass("image-stage--natural");
      await user.click(image);
      expect(image.parentElement).not.toHaveClass("image-stage--natural");

      await user.keyboard("{Escape}");
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
      expect(card).toHaveFocus();

      await user.click(card);
      await user.click(within(screen.getByRole("dialog", { name: "Инфографика" })).getByRole("button", { name: "Закрыть" }));
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
      expect(card).toHaveFocus();
    });

    it("plays a video in the dark player titled with its moment and file; Escape closes it back to the card (С5к)", async () => {
      mockFeed(() => [todayVideo, yesterdayVideo]);
      const user = userEvent.setup();
      renderPanel();
      const [todayCard, yesterdayCard] = await screen.findAllByRole("button", { name: /^Открыть: Видео/ });

      await user.click(todayCard);

      const player = screen.getByRole("dialog", { name: "Видео" });
      expect(within(player).getByText(/^Видео · сегодня 12:00 ·/)).toBeInTheDocument();
      expect(within(player).getByText("video-2026-12-09-120000.mp4")).toBeInTheDocument();
      expect(player.querySelector("video")?.getAttribute("src")).toContain("video-2026-12-09-120000.mp4");
      expect(within(player).getByRole("button", { name: "Скорость" })).toBeInTheDocument();

      await user.keyboard("{Escape}");
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
      expect(todayCard).toHaveFocus();

      await user.click(yesterdayCard);
      expect(within(screen.getByRole("dialog", { name: "Видео" })).getByText(/^Видео · 08\.12 12:00 ·/)).toBeInTheDocument();
    });

    it("tells «Файл не найден» for a video deleted past the app, and the feed reads again without its card (С5и)", async () => {
      let feed: FeedItem[] = [todayVideo];
      const calls = mockFeed(() => feed);
      const user = userEvent.setup();
      renderPanel();
      await user.click(await screen.findByRole("button", { name: /^Открыть: Видео/ }));
      const player = screen.getByRole("dialog", { name: "Видео" });
      feed = [];

      fireEvent.error(player.querySelector("video") as HTMLVideoElement);

      expect(await within(player).findByText("Файл не найден")).toBeInTheDocument();
      expect(screen.queryByRole("button", { name: /^Открыть: Видео/ })).not.toBeInTheDocument();
      expect(callsOf(calls, "project_feed")).toHaveLength(2);
      expect(screen.getByRole("dialog", { name: "Видео" })).toBeInTheDocument();
    });

    it("tells «Не удалось воспроизвести видео» when the unreadable video is still on disk, and keeps its card", async () => {
      const calls = mockFeed(() => [todayVideo]);
      const user = userEvent.setup();
      renderPanel();
      await user.click(await screen.findByRole("button", { name: /^Открыть: Видео/ }));
      const player = screen.getByRole("dialog", { name: "Видео" });

      fireEvent.error(player.querySelector("video") as HTMLVideoElement);

      expect(await within(player).findByText("Не удалось воспроизвести видео")).toBeInTheDocument();
      expect(within(player).queryByText("Файл не найден")).not.toBeInTheDocument();
      expect(callsOf(calls, "project_feed")).toHaveLength(2);
      expect(screen.getByRole("button", { name: /^Открыть: Видео/ })).toBeInTheDocument();
    });

    it("asks the window to open a podcast with the card's moment, and opens no player of its own (С5м)", async () => {
      const podcast: FeedItem = {
        kind: "podcast",
        path: "C:\\data\\media\\podcast-2026-12-09-100000.mp3",
        at: "2026-12-09T10:00:00+02:00",
        chat: null,
        deletable: true,
      };
      mockFeed(() => [podcast]);
      const onOpenPodcast = vi.fn();
      const user = userEvent.setup();
      renderPanel({ onOpenPodcast });

      await user.click(await screen.findByRole("button", { name: /^Открыть: Подкаст/ }));

      expect(onOpenPodcast).toHaveBeenCalledWith({ path: podcast.path, when: "сегодня 10:00" });
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
      expect(document.querySelector("audio")).toBeNull();
    });
  });

  describe("the infographic viewer", () => {
    const versionsOf = (viewer: HTMLElement) => within(within(viewer).getByRole("list", { name: "Версии" })).getAllByRole("button");
    const imageOf = (viewer: HTMLElement) => within(viewer).getByRole("img", { name: "Инфографика" });

    async function openMiddle() {
      mockFeed(() => [newInfographic, oldInfographic, middleInfographic]);
      const user = userEvent.setup();
      renderPanel();
      const cards = await screen.findAllByRole("button", { name: /^Открыть: Инфографика/ });
      await user.click(cards.find((card) => card.textContent?.includes("08.12 11:00")) as HTMLElement);
      return { user, viewer: screen.getByRole("dialog", { name: "Инфографика" }) };
    }

    it("opens on the clicked one, numbered among all the project's infographics, newest on top (С5г)", async () => {
      const { viewer } = await openMiddle();

      expect(within(viewer).getByText("Инфографика · 08.12 11:00 · версия 2 из 3")).toBeInTheDocument();
      expect(versionsOf(viewer).map((button) => button.getAttribute("aria-label"))).toEqual([
        "Версия 3 · сегодня 11:00",
        "Версия 2 · 08.12 11:00",
        "Версия 1 · 07.12 09:00",
      ]);
      expect(versionsOf(viewer)[1]).toHaveAttribute("aria-current", "true");
      expect(versionsOf(viewer)[0]).not.toHaveAttribute("aria-current");
      expect(imageOf(viewer).getAttribute("src")).toContain("infographic-2026-12-08-110000.png");
    });

    it("pages round with «‹ ›» and the arrow keys, and opens a version clicked in the strip (С5г)", async () => {
      const { user, viewer } = await openMiddle();
      const title = (version: string) => within(viewer).getByText(new RegExp(`· версия ${version} из 3$`));
      const next = within(viewer).getByRole("button", { name: "Следующая версия" });
      const previous = within(viewer).getByRole("button", { name: "Предыдущая версия" });

      await user.click(next);
      expect(title("3")).toBeInTheDocument();
      expect(imageOf(viewer).getAttribute("src")).toContain("infographic-2026-12-09-110000.png");
      await user.click(next);
      expect(title("1")).toBeInTheDocument();
      await user.click(previous);
      expect(title("3")).toBeInTheDocument();

      await user.keyboard("{ArrowRight}");
      expect(title("1")).toBeInTheDocument();
      await user.keyboard("{ArrowLeft}");
      expect(title("3")).toBeInTheDocument();
      await user.keyboard("{ArrowLeft}");
      expect(title("2")).toBeInTheDocument();

      await user.click(within(viewer).getByRole("button", { name: "Версия 1 · 07.12 09:00" }));
      expect(title("1")).toBeInTheDocument();
      expect(versionsOf(viewer)[2]).toHaveAttribute("aria-current", "true");
      expect(imageOf(viewer).getAttribute("src")).toContain("infographic-2026-12-07-090000.png");
    });

    it("tells «Других версий пока нет» for the only infographic, with nowhere to page to (С5г)", async () => {
      mockFeed(() => [newInfographic]);
      const user = userEvent.setup();
      renderPanel();

      await user.click(await screen.findByRole("button", { name: /^Открыть: Инфографика/ }));

      const viewer = screen.getByRole("dialog", { name: "Инфографика" });
      expect(within(viewer).getByText("Инфографика · сегодня 11:00 · версия 1 из 1")).toBeInTheDocument();
      expect(within(viewer).getByText("Других версий пока нет")).toBeInTheDocument();
      expect(within(viewer).getByRole("button", { name: "Следующая версия" })).toBeDisabled();
      expect(within(viewer).getByRole("button", { name: "Предыдущая версия" })).toBeDisabled();
    });

    it("tells «Файл не найден» for a version deleted past the app, and the feed reads again without its card (С5и)", async () => {
      let feed: FeedItem[] = [newInfographic, oldInfographic, middleInfographic];
      const calls = mockFeed(() => feed);
      const user = userEvent.setup();
      renderPanel();
      const cards = await screen.findAllByRole("button", { name: /^Открыть: Инфографика/ });
      await user.click(cards.find((card) => card.textContent?.includes("08.12 11:00")) as HTMLElement);
      const viewer = screen.getByRole("dialog", { name: "Инфографика" });
      feed = [newInfographic, oldInfographic];

      fireEvent.error(imageOf(viewer));

      expect(await within(viewer).findByText("Файл не найден")).toBeInTheDocument();
      expect(callsOf(calls, "project_feed")).toHaveLength(2);
      expect(screen.getAllByRole("button", { name: /^Открыть: Инфографика/ })).toHaveLength(2);
      expect(within(viewer).getByText("Инфографика · 08.12 11:00")).toBeInTheDocument();
      expect(versionsOf(viewer)).toHaveLength(2);

      await user.click(within(viewer).getByRole("button", { name: "Следующая версия" }));
      expect(within(viewer).getByText("Инфографика · сегодня 11:00 · версия 2 из 2")).toBeInTheDocument();
      expect(within(viewer).queryByText("Файл не найден")).not.toBeInTheDocument();
    });

    it("tells «Не удалось показать картинку» when the unreadable version is still on disk, and keeps its card", async () => {
      const calls = mockFeed(() => [newInfographic]);
      const user = userEvent.setup();
      renderPanel();
      await user.click(await screen.findByRole("button", { name: /^Открыть: Инфографика/ }));
      const viewer = screen.getByRole("dialog", { name: "Инфографика" });

      fireEvent.error(imageOf(viewer));

      expect(await within(viewer).findByText("Не удалось показать картинку")).toBeInTheDocument();
      expect(within(viewer).queryByText("Файл не найден")).not.toBeInTheDocument();
      expect(callsOf(calls, "project_feed")).toHaveLength(2);
      expect(screen.getByRole("button", { name: /^Открыть: Инфографика/ })).toBeInTheDocument();
    });

    it("tries the unreadable version again when paged back to, and tells the verdict again", async () => {
      mockFeed(() => [newInfographic, middleInfographic]);
      const user = userEvent.setup();
      renderPanel();
      const cards = await screen.findAllByRole("button", { name: /^Открыть: Инфографика/ });
      await user.click(cards.find((card) => card.textContent?.includes("08.12 11:00")) as HTMLElement);
      const viewer = screen.getByRole("dialog", { name: "Инфографика" });
      fireEvent.error(imageOf(viewer));
      expect(await within(viewer).findByText("Не удалось показать картинку")).toBeInTheDocument();

      await user.click(within(viewer).getByRole("button", { name: "Следующая версия" }));
      await user.click(within(viewer).getByRole("button", { name: "Предыдущая версия" }));

      expect(imageOf(viewer).getAttribute("src")).toContain("infographic-2026-12-08-110000.png");
      fireEvent.error(imageOf(viewer));
      expect(await within(viewer).findByText("Не удалось показать картинку")).toBeInTheDocument();
    });
  });

  describe("making media", () => {
    it("shows its own generation as a card atop «Сегодня», at the stage the app tells, with its time (С5з)", async () => {
      vi.useRealTimers();
      vi.useFakeTimers({ toFake: ["Date", "setInterval", "clearInterval", "setTimeout", "clearTimeout"] });
      let release: (file: MediaFile) => void = () => {};
      let generating: MediaGenerating | null = null;
      const calls = mockFeed(() => [], {
        video: () => new Promise<MediaFile>((resolve) => (release = resolve)),
        media_generating: () => generating,
      });
      renderPanel();
      await act(async () => {});
      expect(screen.queryByRole("group", { name: "Сегодня" })).not.toBeInTheDocument();

      fireEvent.click(screen.getByRole("button", { name: "Видео" }));
      generating = { kind: "video", stage: "generating" };
      await act(async () => {});
      await act(async () => {
        vi.advanceTimersByTime(42_000);
      });

      const today = screen.getByRole("group", { name: "Сегодня" });
      const card = within(today).getByRole("status");
      expect(card).toHaveTextContent("Видео");
      expect(within(card).getByText("шаг 2 из 3 · генерация")).toBeInTheDocument();
      expect(within(card).getByText("0:42")).toBeInTheDocument();
      expect(card).toHaveAttribute("title", "обычно 5–15 минут");
      const ring = within(card).getByRole("progressbar", { name: "Этап создания" });
      expect(ring).toHaveAttribute("aria-valuemin", "1");
      expect(ring).toHaveAttribute("aria-valuemax", "3");
      expect(ring).toHaveAttribute("aria-valuenow", "2");
      expect(ring).toHaveAttribute("aria-valuetext", "генерация");
      const arcs = ring.querySelectorAll(".stage-arc");
      expect([...arcs].map((arc) => arc.getAttribute("class"))).toEqual([
        "stage-arc is-done",
        "stage-arc is-current",
        "stage-arc",
      ]);
      expect(card.querySelector(".feed-creating-step")).toBeNull();
      expect(screen.getByRole("button", { name: "Подкаст" })).toBeDisabled();
      expect(callsOf(calls, "video")).toEqual([{ root: ROOT }]);

      generating = { kind: "video", stage: "saving" };
      await act(async () => {
        vi.advanceTimersByTime(1_100);
      });
      expect(within(card).getByText("шаг 3 из 3 · сохранение")).toBeInTheDocument();
      expect(ring).toHaveAttribute("aria-valuenow", "3");
      expect([...ring.querySelectorAll(".stage-arc")].map((arc) => arc.getAttribute("class"))).toEqual([
        "stage-arc is-done",
        "stage-arc is-done",
        "stage-arc is-current",
      ]);

      generating = null;
      await act(async () => release({ path: "C:\\data\\video.mp4", made_at: "2026-12-09T15:00:00+02:00" }));
      expect(screen.queryByRole("status")).not.toBeInTheDocument();
      expect(callsOf(calls, "project_feed").length).toBeGreaterThanOrEqual(2);
      expect(callsOf(calls, "media_state")).toEqual([]);
    });

    it("starts its own generation at the first stage before the app tells one", async () => {
      mockFeed(() => [], { video: () => new Promise<MediaFile>(() => {}) });
      const user = userEvent.setup();
      renderPanel();

      await user.click(await screen.findByRole("button", { name: "Видео" }));

      const card = screen.getByRole("status");
      expect(within(card).getByText("шаг 1 из 3 · отправка")).toBeInTheDocument();
      const ring = within(card).getByRole("progressbar", { name: "Этап создания" });
      expect(ring).toHaveAttribute("aria-valuetext", "отправка");
      expect([...ring.querySelectorAll(".stage-arc")].map((arc) => arc.getAttribute("class"))).toEqual([
        "stage-arc is-current",
        "stage-arc",
        "stage-arc",
      ]);
    });

    it("names the kinds in full for those who hear the short buttons", async () => {
      mockFeed(() => []);
      renderPanel();

      expect(await screen.findByRole("button", { name: "Инфографика" })).toHaveTextContent("Инфо");
    });

    it("draws the media actions as tiles: a badge in the kind's colour with its icon over a short caption", async () => {
      mockFeed(() => []);
      renderPanel();

      const tiles = [
        ["Инфографика", "Инфо", "info"],
        ["Подкаст", "Подкаст", "pod"],
        ["Видео", "Видео", "vid"],
      ] as const;
      for (const [full, caption, hue] of tiles) {
        const tile = await screen.findByRole("button", { name: full });
        expect(tile).toHaveTextContent(new RegExp(`^${caption}$`));
        expect(tile).toHaveAttribute("title", full);
        expect(tile).toHaveClass(`action-tile--${hue}`);
        expect(tile.querySelector(".action-badge svg path")).not.toBeNull();
      }
    });

    it("gives a card the same icon as the action that makes it", async () => {
      mockFeed(() => [
        { kind: "video", path: "media/v.mp4", at: "2026-12-08T12:00:00+02:00", chat: null, deletable: true },
        { kind: "summary", path: "docs/summaries/s.md", at: "2026-12-08T11:00:00+02:00", chat: null, deletable: true },
      ]);
      renderPanel();

      const iconOf = (root: Element) => root.querySelector("svg path")?.getAttribute("d");
      const tile = await screen.findByRole("button", { name: "Видео" });
      const card = await screen.findByRole("button", { name: "Открыть: Видео v.mp4" });
      expect(iconOf(card)).toBe(iconOf(tile));
      expect(card.querySelector(".feed-icon")).toHaveClass("feed-icon--video");
    });

    it("explains a hit limit as an alert", async () => {
      mockFeed(() => [], {
        podcast: () => Promise.reject({ kind: "provider", message: "лимит Gemini Notebook исчерпан" } satisfies CommandError),
      });
      const user = userEvent.setup();
      renderPanel();

      await user.click(await screen.findByRole("button", { name: "Подкаст" }));

      expect(await screen.findByRole("alert")).toHaveTextContent("лимит Gemini Notebook исчерпан");
      expect(screen.getByRole("button", { name: "Подкаст" })).toBeEnabled();
      expect(screen.queryByRole("status")).not.toBeInTheDocument();
    });

    it("hints to sync first when the project is not synced", async () => {
      mockFeed(() => [], {
        infographic: () =>
          Promise.reject({ kind: "not_synced", message: "Проект ещё не синхронизирован" } satisfies CommandError),
      });
      const user = userEvent.setup();
      renderPanel();

      await user.click(await screen.findByRole("button", { name: "Инфографика" }));

      expect(await screen.findByRole("status")).toHaveTextContent("Проект ещё не синхронизирован");
      expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    });

    it("picks up a generation started before the window was reloaded and reads the feed when it ends", async () => {
      vi.useRealTimers();
      vi.useFakeTimers({ toFake: ["Date", "setTimeout", "clearTimeout"] });
      let generating: MediaGenerating | null = { kind: "podcast", stage: "saving" };
      const calls = mockFeed(() => [], { media_generating: () => generating });
      renderPanel();
      await act(async () => {});

      const card = within(screen.getByRole("group", { name: "Сегодня" })).getByRole("status");
      expect(card).toHaveTextContent("Подкаст");
      expect(within(card).getByText("шаг 3 из 3 · сохранение")).toBeInTheDocument();
      expect(card.querySelector(".feed-creating-time")).toBeNull();
      expect(screen.getByRole("button", { name: "Видео" })).toBeDisabled();

      generating = null;
      const feedReads = callsOf(calls, "project_feed").length;
      await act(async () => {
        vi.advanceTimersByTime(3_100);
      });

      expect(screen.queryByRole("status")).not.toBeInTheDocument();
      expect(callsOf(calls, "project_feed").length).toBeGreaterThan(feedReads);
      expect(callsOf(calls, "media_state")).toEqual([]);
    });

    it("puts a stopwatch at the card's right: the time it runs inside a ring, the stage ring around the icon left alone", async () => {
      vi.useRealTimers();
      vi.useFakeTimers({ toFake: ["Date", "setTimeout", "clearTimeout", "setInterval", "clearInterval"] });
      mockFeed(() => [], { video: () => new Promise<MediaFile>(() => {}), media_generating: () => null });
      renderPanel();
      await act(async () => {});
      fireEvent.click(screen.getByRole("button", { name: "Видео" }));
      await act(async () => {
        vi.advanceTimersByTime(42_000);
      });

      const card = within(screen.getByRole("group", { name: "Сегодня" })).getByRole("status");
      const stop = within(card).getByRole("button", { name: "Остановить создание: Видео, идёт 0:42" });
      expect(stop).toHaveClass("feed-creating-dial");
      expect(stop).toHaveAttribute("title", "Остановить создание");
      expect(stop).toHaveTextContent("0:42");
      expect(stop.style.getPropertyValue("--sweep")).toBe("252deg");
      expect(card.lastElementChild).toBe(stop);
      expect(card.querySelector(".feed-creating-badge button")).toBeNull();
      expect(card.querySelector(".feed-creating-time")).toBeNull();
      stop.focus();
      expect(stop).toHaveFocus();
    });

    it("tells why a generation picked up after a reload failed", async () => {
      vi.useRealTimers();
      vi.useFakeTimers({ toFake: ["Date", "setTimeout", "clearTimeout"] });
      let generating: MediaGenerating | null = { kind: "podcast", stage: "generating" };
      let failure: MediaFailure | null = null;
      mockFeed(() => [], { media_generating: () => generating, media_failure: () => failure });
      renderPanel();
      await act(async () => {});
      expect(screen.queryByRole("alert")).not.toBeInTheDocument();

      generating = null;
      failure = { media: "podcast", error: { kind: "provider", message: "Gemini Notebook не закончил за 45 минут" } };
      await act(async () => {
        vi.advanceTimersByTime(3_100);
      });

      expect(screen.getByRole("alert")).toHaveTextContent("Подкаст: Gemini Notebook не закончил за 45 минут");
      expect(screen.getByRole("button", { name: "Подкаст" })).toBeEnabled();
    });

    it("tells why a generation failed before the window opened, in its folder only, until the next one starts", async () => {
      const failure: MediaFailure = { media: "video", error: { kind: "provider", message: "нет связи" } };
      mockFeed(() => [], {
        media_failure: ({ root }) => (root === ROOT ? failure : null),
        video: () => new Promise<MediaFile>(() => {}),
      });
      const { rerender } = renderPanel();
      expect(await screen.findByRole("alert")).toHaveTextContent("Видео: нет связи");

      rerender(<FeedPanel root={"D:\\Другой"} provider="fake" />);
      await waitFor(() => expect(screen.queryByRole("alert")).not.toBeInTheDocument());

      rerender(<FeedPanel root={ROOT} provider="fake" />);
      expect(await screen.findByRole("alert")).toHaveTextContent("Видео: нет связи");
      fireEvent.click(screen.getByRole("button", { name: "Видео" }));
      expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    });

    it("keeps its own generation in sight when a folder with an earlier failure is opened", async () => {
      const failure: MediaFailure = { media: "video", error: { kind: "provider", message: "нет связи" } };
      const calls = mockFeed(() => [], {
        media_failure: ({ root }) => (root === ROOT ? null : failure),
        podcast: () => new Promise<MediaFile>(() => {}),
      });
      const { rerender } = renderPanel();
      fireEvent.click(await screen.findByRole("button", { name: "Подкаст" }));
      expect(await screen.findByRole("button", { name: /Остановить создание: Подкаст/ })).toBeInTheDocument();

      rerender(<FeedPanel root={"D:\\Другой"} provider="fake" />);
      await waitFor(() => expect(callsOf(calls, "media_failure")).toContainEqual({ root: "D:\\Другой" }));
      await act(async () => {});

      expect(screen.queryByRole("alert")).not.toBeInTheDocument();
      expect(screen.getByRole("button", { name: /Остановить создание: Подкаст/ })).toBeInTheDocument();
    });

    describe("a failure the folded feed unfolds for", () => {
      const OTHER = "D:\\Другой";
      const REFUSED: CommandError = { kind: "provider", message: "нет связи" };
      const FAILED: MediaFailure = { media: "podcast", error: REFUSED };
      const never = () => new Promise<never>(() => {});
      const settle = async () => {
        await act(async () => {});
        await act(async () => {});
      };

      async function open(handlers: Parameters<typeof mockFeed>[1], props: Parameters<typeof renderPanel>[0] = {}) {
        const onRunTold = vi.fn();
        mockFeed(() => [], handlers);
        const view = renderPanel({ onRunTold, ...props });
        await settle();
        const show = async (root: string) => {
          view.rerender(<FeedPanel root={root} provider="fake" onRunTold={onRunTold} />);
          await settle();
        };
        return { onRunTold, show };
      }

      /** The window reloaded: all it held is gone, what it kept in `sessionStorage` stays. */
      async function reload(...[handlers, props]: Parameters<typeof open>) {
        cleanup();
        return open(handlers, props);
      }

      async function startPodcast() {
        fireEvent.click(screen.getByRole("button", { name: "Подкаст" }));
        await settle();
      }

      it("tells of its own failed generation once, and not again after a reload", async () => {
        const { onRunTold } = await open({
          podcast: () => {
            throw REFUSED;
          },
        });
        await startPodcast();
        expect(screen.getByRole("alert")).toHaveTextContent("нет связи");
        expect(onRunTold).toHaveBeenCalledTimes(1);

        const later = await reload({ media_failure: () => FAILED });
        expect(screen.getByRole("alert")).toHaveTextContent("Подкаст: нет связи");
        expect(later.onRunTold, "an old failure by now").not.toHaveBeenCalled();
      });

      it("tells of one that failed while the window loaded, once", async () => {
        await open({ podcast: never });
        await startPodcast();

        const first = await reload({ media_failure: () => FAILED });
        expect(screen.getByRole("alert")).toHaveTextContent("Подкаст: нет связи");
        expect(first.onRunTold).toHaveBeenCalledTimes(1);

        const second = await reload({ media_failure: () => FAILED });
        expect(screen.getByRole("alert")).toHaveTextContent("Подкаст: нет связи");
        expect(second.onRunTold, "an old failure by now").not.toHaveBeenCalled();
      });

      it("tells of one picked up after a reload once it fails, and not again after the next reload", async () => {
        vi.useRealTimers();
        vi.useFakeTimers({ toFake: ["Date", "setTimeout", "clearTimeout"] });
        let generating: MediaGenerating | null = { kind: "podcast", stage: "generating" };
        const { onRunTold } = await open({ media_generating: () => generating, media_failure: () => (generating === null ? FAILED : null) });
        expect(onRunTold).not.toHaveBeenCalled();

        generating = null;
        await act(async () => {
          vi.advanceTimersByTime(3_100);
        });
        await settle();
        expect(screen.getByRole("alert")).toHaveTextContent("Подкаст: нет связи");
        expect(onRunTold).toHaveBeenCalledTimes(1);

        const later = await reload({ media_failure: () => FAILED });
        expect(later.onRunTold, "an old failure by now").not.toHaveBeenCalled();
      });

      it("keeps quiet about one the person stopped, before a reload and after it", async () => {
        const { onRunTold } = await open({
          podcast: () => {
            throw { kind: "cancelled", message: "Создание отменено" } satisfies CommandError;
          },
        });
        await startPodcast();
        expect(onRunTold).not.toHaveBeenCalled();

        const later = await reload({ media_failure: () => FAILED });
        expect(later.onRunTold).not.toHaveBeenCalled();
      });

      it("keeps quiet about a failure met by a window that started nothing", async () => {
        const { onRunTold } = await open({ media_failure: () => FAILED });

        expect(screen.getByRole("alert")).toHaveTextContent("Подкаст: нет связи");
        expect(onRunTold).not.toHaveBeenCalled();
      });

      it("keeps it for the generation's own project and mode, told once that project is shown", async () => {
        await open({ podcast: never });
        await startPodcast();

        const failure = ({ root }: Record<string, unknown>) => (root === ROOT ? FAILED : null);
        const real = await reload({ media_failure: () => FAILED }, { provider: "notebooklm" });
        expect(real.onRunTold, "the other mode").not.toHaveBeenCalled();
        const { onRunTold, show } = await reload({ media_failure: failure }, { root: OTHER });
        expect(onRunTold, "another project").not.toHaveBeenCalled();

        await show(ROOT);

        expect(onRunTold).toHaveBeenCalledTimes(1);
      });

      it("keeps its own failure from the project shown instead, and tells it once back in its own", async () => {
        let refuse: (error: CommandError) => void = () => {};
        let failure: MediaFailure | null = null;
        const { onRunTold, show } = await open({
          podcast: () => new Promise<MediaFile>((_, reject) => (refuse = reject)),
          media_failure: ({ root }) => (root === ROOT ? failure : null),
        });
        await startPodcast();
        await show(OTHER);

        failure = FAILED;
        await act(async () => refuse(REFUSED));
        await settle();
        expect(screen.queryByRole("alert")).not.toBeInTheDocument();
        expect(screen.getByRole("button", { name: "Подкаст" })).toBeEnabled();
        expect(onRunTold, "another project is shown").not.toHaveBeenCalled();

        await show(ROOT);

        expect(screen.getByRole("alert")).toHaveTextContent("Подкаст: нет связи");
        expect(onRunTold).toHaveBeenCalledTimes(1);
      });

      it("does not take a late word that it still goes on for a new generation", async () => {
        vi.useRealTimers();
        vi.useFakeTimers({ toFake: ["Date", "setTimeout", "clearTimeout"] });
        const GOING: MediaGenerating = { kind: "podcast", stage: "generating" };
        let refuse: (error: CommandError) => void = () => {};
        let failure: MediaFailure | null = null;
        let answers: ((going: MediaGenerating | null) => void)[] = [];
        let asked: () => unknown = () => null;
        const { onRunTold, show } = await open({
          podcast: () => new Promise<MediaFile>((_, reject) => (refuse = reject)),
          media_generating: () => asked(),
          media_failure: ({ root }) => (root === ROOT ? failure : null),
        });
        await startPodcast();
        await show(OTHER);
        asked = () => new Promise((resolve) => answers.push(resolve));
        await show(ROOT);

        failure = FAILED;
        await act(async () => refuse(REFUSED));
        await settle();
        expect(onRunTold).toHaveBeenCalledTimes(1);
        expect(answers, "asked before the end, not answered yet").not.toHaveLength(0);

        asked = () => null;
        await act(async () => answers.forEach((answer) => answer(GOING)));
        await settle();
        expect(screen.getByRole("alert")).toHaveTextContent("нет связи");
        await act(async () => {
          vi.advanceTimersByTime(3_100);
        });
        await settle();

        expect(onRunTold).toHaveBeenCalledTimes(1);
      });

      it("leaves a generation still waiting here to tell of its own end, once", async () => {
        let refuse: (error: CommandError) => void = () => {};
        let failure: MediaFailure | null = null;
        const { onRunTold, show } = await open({
          podcast: () => new Promise<MediaFile>((_, reject) => (refuse = reject)),
          media_failure: () => failure,
        });
        await startPodcast();
        await show(OTHER);

        /* The app keeps the failure before the command answers. */
        failure = FAILED;
        await show(ROOT);
        expect(onRunTold).not.toHaveBeenCalled();
        await act(async () => refuse(REFUSED));
        await settle();

        expect(onRunTold).toHaveBeenCalledTimes(1);
      });
    });

    it("tells that media spend the notebook's daily limit, and only with the real notebook", async () => {
      mockFeed(() => []);
      const { rerender } = renderPanel({ provider: "notebooklm" });
      const cost = "Расходует дневной лимит Gemini Notebook";
      for (const name of ["Инфографика", "Подкаст", "Видео"]) {
        const button = await screen.findByRole("button", { name });
        expect(button).toHaveAccessibleDescription(expect.stringContaining(cost));
        expect(button.getAttribute("title")).toContain(cost);
      }

      rerender(<FeedPanel root={ROOT} provider="fake" />);

      for (const name of ["Инфографика", "Подкаст", "Видео"]) {
        const button = await screen.findByRole("button", { name });
        await waitFor(() => expect(button.getAttribute("title")).not.toContain(cost));
      }
    });

    it("gives a creation picked up after a reload a stopwatch without a time", async () => {
      mockFeed(() => [], { media_generating: () => ({ kind: "podcast", stage: "generating" }) });
      renderPanel();

      const stop = await screen.findByRole("button", { name: "Остановить создание: Подкаст" });
      expect(stop).toHaveClass("feed-creating-dial");
      expect(stop).toHaveTextContent("");
    });

    it("stops its own generation at once and hands the window what to tell, with a way to start it again (С1)", async () => {
      vi.useRealTimers();
      vi.useFakeTimers({ toFake: ["Date", "setTimeout", "clearTimeout"] });
      let refuse: (error: CommandError) => void = () => {};
      let generating: MediaGenerating | null = null;
      const calls = mockFeed(() => [], {
        video: () => {
          generating = { kind: "video", stage: "generating" };
          return new Promise<MediaFile>((_, reject) => (refuse = reject));
        },
        media_generating: () => generating,
        cancel_creation: () => {
          generating = null;
          refuse({ kind: "cancelled", message: "Создание отменено" });
          return null;
        },
      });
      const onActions = vi.fn();
      const lastSet = () => onActions.mock.lastCall?.[0] as ActionSet | undefined;
      renderPanel({ onActions });
      await act(async () => {});
      fireEvent.click(screen.getByRole("button", { name: "Видео" }));
      await act(async () => {});

      await act(async () => {
        fireEvent.click(screen.getByRole("button", { name: /^Остановить создание: Видео/ }));
      });

      expect(callsOf(calls, "cancel_creation")).toEqual([{ root: ROOT, kind: "media" }]);
      expect(lastSet()?.notice).toMatchObject({ kind: "vid", told: "Создание отменено" });
      expect(screen.queryByText(/Создание отменено/)).not.toBeInTheDocument();
      expect(screen.queryByRole("alert")).not.toBeInTheDocument();
      expect(screen.getByRole("button", { name: "Видео" })).toBeEnabled();

      await act(async () => lastSet()!.notice!.again());
      expect(callsOf(calls, "video")).toHaveLength(2);
      expect(lastSet()?.notice ?? null).toBeNull();
    });

    it("keeps the notice for 8 seconds only", async () => {
      vi.useRealTimers();
      vi.useFakeTimers({ toFake: ["Date", "setTimeout", "clearTimeout"] });
      let refuse: (error: CommandError) => void = () => {};
      mockFeed(() => [], {
        video: () => new Promise<MediaFile>((_, reject) => (refuse = reject)),
        media_generating: () => null,
        cancel_creation: () => {
          refuse({ kind: "cancelled", message: "Создание отменено" });
          return null;
        },
      });
      const onActions = vi.fn();
      const lastSet = () => onActions.mock.lastCall?.[0] as ActionSet | undefined;
      renderPanel({ onActions });
      await act(async () => {});
      fireEvent.click(screen.getByRole("button", { name: "Видео" }));
      await act(async () => {});
      await act(async () => {
        fireEvent.click(screen.getByRole("button", { name: /^Остановить создание/ }));
      });
      await act(async () => {
        vi.advanceTimersByTime(7_900);
      });
      expect(lastSet()?.notice).toMatchObject({ kind: "vid" });

      await act(async () => {
        vi.advanceTimersByTime(200);
      });
      expect(lastSet()?.notice ?? null).toBeNull();
    });

    it("tells what a stopped media left in the notebook, as the app words it (С1а–С1в)", async () => {
      vi.useRealTimers();
      vi.useFakeTimers({ toFake: ["Date", "setTimeout", "clearTimeout"] });
      const told = "Создание отменено, подкаст остался в блокноте";
      let refuse: (error: CommandError) => void = () => {};
      let generating: MediaGenerating | null = null;
      mockFeed(() => [], {
        podcast: () => {
          generating = { kind: "podcast", stage: "saving" };
          return new Promise<MediaFile>((_, reject) => (refuse = reject));
        },
        media_generating: () => generating,
        cancel_creation: () => {
          generating = null;
          refuse({ kind: "cancelled", message: told });
          return null;
        },
      });
      const onActions = vi.fn();
      renderPanel({ onActions });
      await act(async () => {});
      fireEvent.click(screen.getByRole("button", { name: "Подкаст" }));
      await act(async () => {});

      await act(async () => {
        fireEvent.click(screen.getByRole("button", { name: /^Остановить создание: Подкаст/ }));
      });

      expect((onActions.mock.lastCall?.[0] as ActionSet).notice).toMatchObject({ kind: "pod", told });
    });

    it("stops its generation in the project it was started for, though another project is shown since", async () => {
      vi.useRealTimers();
      vi.useFakeTimers({ toFake: ["Date", "setTimeout", "clearTimeout"] });
      const calls = mockFeed(() => [], {
        video: () => new Promise<MediaFile>(() => {}),
        media_generating: () => null,
        cancel_creation: () => null,
      });
      const { rerender } = renderPanel();
      await act(async () => {});
      fireEvent.click(screen.getByRole("button", { name: "Видео" }));
      await act(async () => {});

      rerender(<FeedPanel root="D:\\Other" provider="fake" />);
      await act(async () => {});
      const stop = screen.queryByRole("button", { name: /^Остановить создание/ });
      if (stop !== null) {
        await act(async () => {
          fireEvent.click(stop);
        });
      }

      expect(callsOf(calls, "cancel_creation").every((call) => (call as { root: string }).root === ROOT)).toBe(true);
    });

    it("stops a generation picked up after a reload with the same stop (С4)", async () => {
      vi.useRealTimers();
      vi.useFakeTimers({ toFake: ["Date", "setTimeout", "clearTimeout"] });
      const calls = mockFeed(() => [], {
        media_generating: () => ({ kind: "podcast", stage: "generating" }),
        cancel_creation: () => null,
      });
      const onActions = vi.fn();
      renderPanel({ onActions });
      await act(async () => {});

      await act(async () => {
        fireEvent.click(screen.getByRole("button", { name: "Остановить создание: Подкаст" }));
      });

      expect(callsOf(calls, "cancel_creation")).toEqual([{ root: ROOT, kind: "media" }]);
      expect((onActions.mock.lastCall?.[0] as ActionSet).notice).toMatchObject({ kind: "pod", told: "Создание отменено" });
    });

    it("has no media buttons when the provider cannot make media", async () => {
      mockFeed(() => [], { media_supported: () => false });
      renderPanel();

      await screen.findByText(/Здесь появится всё/);
      await act(async () => {});
      expect(screen.queryByRole("button", { name: "Видео" })).not.toBeInTheDocument();
      expect(screen.queryByRole("button", { name: "Инфографика" })).not.toBeInTheDocument();
    });
  });

  describe("what is running in the chat", () => {
    it("puts it as a card of its kind first in «Сегодня», above what was made (С5з)", async () => {
      const creating: Creating = { kind: "doc", stage: "sending", startedAt: Date.parse("2026-12-09T14:59:00+02:00") };
      mockFeed(() => [report]);
      renderPanel({ chatActions: { actions: [], creating: [creating] } });

      const today = await screen.findByRole("group", { name: "Сегодня" });
      const card = within(today).getByRole("status");
      expect(card).toHaveTextContent("Документ");
      expect(card).toHaveClass("feed-creating--doc");
      expect(within(card).getByText("шаг 1 из 3 · отправка")).toBeInTheDocument();
      expect(card.querySelector(".feed-creating-time")).toHaveTextContent("1:00");
      expect(today.children[1]).toBe(card);
    });

    it("reads the feed again when the window asks", async () => {
      const calls = mockFeed(() => []);
      const { rerender } = renderPanel({ refresh: 0 });
      await screen.findByText(/Здесь появится всё/);
      const reads = callsOf(calls, "project_feed").length;

      rerender(<FeedPanel root={ROOT} provider="fake" refresh={1} />);

      await vi.waitFor(() => expect(callsOf(calls, "project_feed").length).toBe(reads + 1));
    });
  });

  describe("the row of actions", () => {
    const DRAFT_NO_CONSENT = "Оформление недоступно: отправка в Gemini Notebook не разрешена для этого проекта.";
    const DRAFT_EMPTY = "Оформлять не из чего: чат пуст.";
    const chatRow = (held = false, run: () => void = () => {}): ActionSet => ({
      actions: [{ kind: "doc", caption: "Док", label: "Документ", hints: held ? [DRAFT_NO_CONSENT, DRAFT_EMPTY] : [], disabled: held, run }],
      creating: [],
    });
    const row = () => document.querySelector<HTMLElement>(".feed-actions")!;

    it("draws the summary, the analysis and the chat's document before media, each a coloured badge over a short caption", async () => {
      mockFeed(() => []);
      renderPanel({ chatActions: chatRow() });
      await screen.findByText(/Здесь появится всё/);

      const captions = ["Сводка", "Сверка", "Док"];
      const tiles = [
        within(row()).getByRole("button", { name: "Сводка" }),
        within(row()).getByRole("button", { name: "Сверка" }),
        within(row()).getByRole("button", { name: "Документ" }),
      ];
      tiles.forEach((tile, index) => {
        expect(tile).toHaveTextContent(new RegExp(`^${captions[index]}$`));
        expect(tile.getAttribute("title")).toContain(tile.getAttribute("aria-label"));
        expect(tile.querySelector(".action-badge svg path")).not.toBeNull();
      });
      expect(tiles[0]).toHaveClass("action-tile--sum");
      expect(tiles[1]).toHaveClass("action-tile--report");
      expect(tiles[2]).toHaveClass("action-tile--doc");
      expect(within(row()).getAllByRole("button").slice(0, 3)).toEqual(tiles);
    });

    it("keeps the why-not hints out of the row: visually hidden, still the button's description and in its title", async () => {
      mockFeed(() => []);
      renderPanel({ chatActions: chatRow(true) });
      await screen.findByText(/Здесь появится всё/);

      const hint = within(row()).getByText(DRAFT_EMPTY);
      expect(hint).toHaveClass("visually-hidden");
      expect(within(row()).getByText(DRAFT_NO_CONSENT)).toHaveClass("visually-hidden");
      const draft = within(row()).getByRole("button", { name: "Документ" });
      expect(draft).toBeDisabled();
      expect(draft).toHaveAccessibleDescription(expect.stringContaining(DRAFT_EMPTY));
      expect(draft.getAttribute("title")).toContain(DRAFT_EMPTY);
      expect(within(row()).getByRole("button", { name: "Сверка" }).getAttribute("title")).toContain("3 вопроса блокноту");
    });

    it("tells why the summary and the analysis wait while the knowledge is synced, and nothing once it is", async () => {
      mockFeed(() => []);
      const { rerender } = renderPanel({ syncing: true });
      await screen.findByText(/Здесь появится всё/);
      const tile = (name: string) => within(row()).getByRole("button", { name });

      for (const [name, why] of [
        ["Сводка", "Сводка недоступна, пока обновляются знания о проекте."],
        ["Сверка", "Анализ недоступен, пока обновляются знания о проекте."],
      ]) {
        expect(tile(name)).toBeDisabled();
        expect(tile(name)).toHaveAccessibleDescription(expect.stringContaining(why));
        expect(tile(name).getAttribute("title")).toContain(why);
      }

      rerender(<FeedPanel root={ROOT} provider="fake" syncing={false} />);

      for (const name of ["Сводка", "Сверка"]) {
        expect(tile(name)).toBeEnabled();
        expect(tile(name).getAttribute("title")).not.toContain("обновляются знания");
      }
    });

    it("starts an action through its run", async () => {
      mockFeed(() => []);
      const run = vi.fn();
      const user = userEvent.setup();
      renderPanel({ chatActions: chatRow(false, run) });

      await user.click(await within(row()).findByRole("button", { name: "Документ" }));

      expect(run).toHaveBeenCalledTimes(1);
    });
  });
});
