import { act, fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { mockIPC } from "@tauri-apps/api/mocks";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { Mock } from "vitest";

import type {
  AnalysisState,
  AnswerSource,
  ChatAnswer,
  CommandError,
  Discussion,
  DiscussionStep,
  DocumentDraft,
  EditProposal,
  EditsWritten,
  MismatchReport,
  ProjectSummary,
  Place,
  SavedReport,
} from "./api";
import { ChatPanel } from "./ChatPanel";
import type { ActionSet } from "./feedActions";

const IDLE: AnalysisState = { state: "idle" };
const NO_DISCUSSION: Discussion = { remarks: [] };

type AskHandler = (question: string) => ChatAnswer | Promise<ChatAnswer>;

function mockAsk(onAsk: AskHandler) {
  const calls: Array<{ cmd: string; args: unknown }> = [];
  mockIPC((cmd, args) => {
    calls.push({ cmd, args });
    if (cmd === "ask_in_discussion") return onAsk((args as { question: string }).question);
    if (cmd === "latest_report") return null;
    if (cmd === "analysis_state") return IDLE;
    if (cmd === "discussion") return NO_DISCUSSION;
    throw new Error(`unexpected command ${cmd}`);
  });
  return calls;
}

const decision: ChatAnswer = {
  answer: "Ядро на Rust по выбору автора [1].",
  citations: [
    {
      number: 1,
      package: "Архитектурные решения",
      kind: "docs",
      commit: "abc1234",
      built_at: "2026-11-09 10:00 +02:00",
      cited_text: "Ядро на Rust, блокнот через notebooklm-py.",
      page: null,
    },
  ],
};

const questionBox = () => screen.getByLabelText("Вопрос");
const askButton = () => screen.getByRole("button", { name: "Спросить" });

async function ask(user: ReturnType<typeof userEvent.setup>, question: string) {
  await user.type(questionBox(), question);
  await user.click(askButton());
}

function renderPanel() {
  const user = userEvent.setup();
  render(<ChatPanel chat="c1" root={"D:\\LivingDocs"} provider="fake" />);
  return user;
}

describe("ChatPanel", () => {
  it("shows the wait, then the answer with package, commit and build date of each citation", async () => {
    let release: (answer: ChatAnswer) => void = () => {};
    const calls = mockAsk(() => new Promise((resolve) => (release = resolve)));
    const user = renderPanel();

    await ask(user, "Почему ядро на Rust?");

    expect(await screen.findByText("Блокнот думает…")).toBeInTheDocument();
    expect(askButton()).toBeDisabled();
    expect(calls).toContainEqual({ cmd: "ask_in_discussion", args: { root: "D:\\LivingDocs", chat: "c1", question: "Почему ядро на Rust?" } });

    release(decision);

    expect(await screen.findByText(/Ядро на Rust по выбору автора/)).toHaveTextContent("Ядро на Rust по выбору автора [1].");
    expect(screen.getByText("[1] Архитектурные решения · коммит abc1234 · 2026-11-09 10:00 +02:00")).toBeInTheDocument();
    expect(screen.getByText("Ядро на Rust, блокнот через notebooklm-py.")).toBeInTheDocument();
    expect(screen.queryByText("Блокнот думает…")).not.toBeInTheDocument();
    expect(questionBox()).toHaveValue("");
  });

  it("keeps earlier questions and answers of the session in the history", async () => {
    mockAsk((question) => ({ answer: `Ответ на «${question}»`, citations: [] }));
    const user = renderPanel();

    await ask(user, "Что такое пакет?");
    await screen.findByText("Ответ на «Что такое пакет?»");
    await ask(user, "Что такое манифест?");
    await screen.findByText("Ответ на «Что такое манифест?»");

    expect(screen.getByText("Что такое пакет?")).toBeInTheDocument();
    expect(screen.getByText("Ответ на «Что такое пакет?»")).toBeInTheDocument();
    expect(screen.getByText("Что такое манифест?")).toBeInTheDocument();
  });

  it("marks an answer given after a failed sync as maybe stale, and only that one", async () => {
    mockAsk((question) => ({
      answer: `Ответ на «${question}»`,
      citations: [],
      knowledge_may_be_stale: question === "Что такое пакет?",
    }));
    const user = renderPanel();

    await ask(user, "Что такое пакет?");
    await screen.findByText("Ответ на «Что такое пакет?»");
    await ask(user, "Что такое манифест?");
    await screen.findByText("Ответ на «Что такое манифест?»");

    const [stale, fresh] = screen.getAllByRole("listitem").filter((item) => item.classList.contains("chat-turn"));
    expect(within(stale).getByText(/Знания могли устареть/)).toBeInTheDocument();
    expect(within(fresh).queryByText(/Знания могли устареть/)).not.toBeInTheDocument();
  });

  it("shows a provider error in the chat next to its question", async () => {
    mockAsk(() => {
      const error: CommandError = { kind: "provider", message: "Блокнот недоступен: нет связи с Gemini Notebook" };
      throw error;
    });
    const user = renderPanel();

    await ask(user, "Почему ядро на Rust?");

    expect(await screen.findByRole("alert")).toHaveTextContent("Блокнот недоступен: нет связи с Gemini Notebook");
    expect(screen.getByText("Почему ядро на Rust?")).toBeInTheDocument();
    expect(screen.queryByText("Блокнот думает…")).not.toBeInTheDocument();
  });

  it("shows a refused question's reason and gives the question back to the box to shorten it", async () => {
    const reason = "Вопрос слишком длинный для блокнота: 3501 знаков из 3500 — сократите его";
    mockAsk(() => {
      const error: CommandError = { kind: "refused", message: reason };
      throw error;
    });
    const user = renderPanel();

    await ask(user, "Почему ядро на Rust?");

    expect(await screen.findByRole("alert")).toHaveTextContent(reason);
    expect(questionBox()).toHaveValue("Почему ядро на Rust?");
  });

  it("leaves the box empty after a question the notebook failed to answer", async () => {
    mockAsk(() => {
      const error: CommandError = { kind: "provider", message: "Блокнот недоступен: нет связи с Gemini Notebook" };
      throw error;
    });
    const user = renderPanel();

    await ask(user, "Почему ядро на Rust?");

    await screen.findByRole("alert");
    expect(questionBox()).toHaveValue("");
  });

  it("asks to sync first when the project was never synced", async () => {
    mockAsk(() => {
      const error: CommandError = {
        kind: "not_synced",
        message: "Проект ещё не синхронизирован — дождитесь «Знания актуальны» в шапке чата",
      };
      throw error;
    });
    const user = renderPanel();

    await ask(user, "Почему ядро на Rust?");

    expect(await screen.findByRole("status")).toHaveTextContent(
      "Проект ещё не синхронизирован — дождитесь «Знания актуальны» в шапке чата",
    );
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("labels a citation of a source outside the project", async () => {
    mockAsk(() => ({
      answer: "Так решил автор [1].",
      citations: [{ number: 1, package: null, kind: null, commit: null, built_at: null, cited_text: "Заметка пользователя.", page: null }],
    }));
    const user = renderPanel();

    await ask(user, "Почему ядро на Rust?");

    expect(await screen.findByText("[1] источник вне проекта")).toBeInTheDocument();
  });

  it("captions every question with the project and provider it was asked of", async () => {
    mockAsk((question) => ({ answer: `Ответ на «${question}»`, citations: [] }));
    const user = userEvent.setup();
    const { rerender } = render(<ChatPanel chat="c1" root={"D:\\LivingDocs-007\\"} provider="fake" />);

    await ask(user, "Что такое пакет?");
    await screen.findByText("Ответ на «Что такое пакет?»");
    expect(screen.getByText("LivingDocs-007 · Фейковый")).toBeInTheDocument();

    rerender(<ChatPanel chat="c1" root={"D:\\LivingDocs"} provider="notebooklm" />);
    await ask(user, "Что такое манифест?");
    await screen.findByText("Ответ на «Что такое манифест?»");

    expect(screen.getByText("LivingDocs · Gemini Notebook")).toBeInTheDocument();
    expect(screen.queryByText("LivingDocs-007 · Фейковый")).not.toBeInTheDocument();
  });

  it("renders bold, inline code and headings of the notebook's Markdown without raw markers", async () => {
    mockAsk(() => ({
      answer: "**Манифест** — запись `manifest.json` [1].\n## Итог\nВсё.",
      citations: [
        {
          number: 1,
          package: "Архитектурные решения",
          kind: "docs",
          commit: "abc1234",
          built_at: "2026-11-09 10:00 +02:00",
          cited_text: "# Ядро на Rust, блокнот через `notebooklm-py`",
          page: null,
        },
      ],
    }));
    const user = renderPanel();

    await ask(user, "Что такое манифест?");

    const answer = await screen.findByText((_, element) => element?.classList.contains("chat-answer") ?? false);
    expect(answer.querySelector("strong")).toHaveTextContent("Манифест");
    expect(answer.querySelector("code")).toHaveTextContent("manifest.json");
    expect(answer.textContent).toBe("Манифест — запись manifest.json [1].\nИтог\nВсё.");
    const quote = screen.getByRole("blockquote");
    expect(quote.textContent).toBe("Ядро на Rust, блокнот через notebooklm-py");
    expect(quote.querySelector("code")).toHaveTextContent("notebooklm-py");
  });

  it("does not ask an empty question", async () => {
    const calls = mockAsk(() => decision);
    const user = renderPanel();

    expect(askButton()).toBeDisabled();
    await user.type(questionBox(), "   ");
    expect(askButton()).toBeDisabled();
    expect(calls.filter((call) => call.cmd === "ask_in_discussion")).toEqual([]);
  });

  it("invites a first question while the chat is empty, and drops the invitation once asked", async () => {
    mockAsk(() => decision);
    const user = renderPanel();

    expect(screen.getByText("Спросите о проекте")).toBeInTheDocument();
    expect(screen.getByText("Ответ придёт со сносками на документацию и код.")).toBeInTheDocument();
    expect(screen.queryByText(/найдёт несоответствия/)).not.toBeInTheDocument();

    await ask(user, "Почему ядро на Rust?");

    expect(await screen.findByText("Почему ядро на Rust?")).toBeInTheDocument();
    expect(screen.queryByText(/Спросите о проекте/)).not.toBeInTheDocument();
  });
});

const comparison: ChatAnswer = {
  answer: "В глоссарии манифест хранит хеш [1], а в коде он ещё и коммит [2].",
  citations: [
    {
      number: 1,
      package: "Глоссарий домена",
      kind: "docs",
      commit: "abc1234",
      built_at: "2026-11-10 10:00 +02:00",
      cited_text: "Манифест — запись о последней синхронизации.",
      page: null,
    },
    {
      number: 2,
      package: "Код: crates/livingdocs-core",
      kind: "code",
      commit: "abc1234",
      built_at: "2026-11-10 10:00 +02:00",
      cited_text: "pub commit: Option<String>,",
      page: null,
    },
  ],
};

const threeSides: ChatAnswer = {
  answer: "Заказчик требует разрешения [1], архитектура его описывает [2], код проверяет [3].",
  citations: [
    {
      number: 1,
      package: "Документация заказчика",
      kind: "client",
      commit: "abc1234",
      built_at: "2026-11-16 10:00 +02:00",
      cited_text: "NFR-003 Документы уходят в блокнот только с разрешения.",
      page: null,
    },
    {
      number: 2,
      package: "Описание проекта",
      kind: "docs",
      commit: "abc1234",
      built_at: "2026-11-16 10:00 +02:00",
      cited_text: "Разрешение хранится в .livingdocs.json.",
      page: null,
    },
    {
      number: 3,
      package: "Код: crates/livingdocs-core",
      kind: "code",
      commit: "abc1234",
      built_at: "2026-11-16 10:00 +02:00",
      cited_text: "pub fn read_consent(",
      page: null,
    },
  ],
};

type Handlers = Record<string, (args: Record<string, unknown>) => unknown>;

/** Opening a project asks for its latest report and a running analysis: none, unless a test says otherwise. */
const NOTHING_SAVED_OR_RUNNING: Handlers = {
  latest_report: () => null,
  analysis_state: () => IDLE,
  discussion: () => NO_DISCUSSION,
  draftable_documents: () => [],
  discussion_step: () => null,
  creations_running: () => [],
  finished_draft: () => null,
  forget_draft: () => null,
};

function mockCommands(handlers: Handlers) {
  const calls: Array<{ cmd: string; args: unknown }> = [];
  mockIPC((cmd, args) => {
    calls.push({ cmd, args });
    const handler = { ...NOTHING_SAVED_OR_RUNNING, ...handlers }[cmd];
    if (!handler) throw new Error(`unexpected command ${cmd}`);
    return handler(args as Record<string, unknown>);
  });
  return calls;
}

describe("ChatPanel footnotes", () => {
  it("turns [n] into footnotes marked as documentation or code and shows what was compared", async () => {
    mockCommands({ ask_in_discussion: () => comparison });
    const user = renderPanel();

    await ask(user, "Где расходится?");

    expect(await screen.findAllByRole("button", { name: "Сноска 1: документация" })).not.toHaveLength(0);
    expect(screen.getAllByRole("button", { name: "Сноска 2: код" })).not.toHaveLength(0);
    expect(screen.getByText("Сверка: документация [1] ↔ код [2]")).toBeInTheDocument();
  });

  it("cuts a footnote range at the last citation the answer has", async () => {
    mockCommands({ ask_in_discussion: () => ({ ...comparison, answer: "Манифест хранит хеш [1-4000000000]." }) });
    const user = renderPanel();

    await ask(user, "Где расходится?");

    const footnotes = await screen.findAllByRole("button", { name: /^Сноска \d+:/ });
    expect(footnotes.map((footnote) => footnote.textContent)).toEqual(["[1]", "[2]"]);
  });

  it("marks a footnote on the client's documentation as a third kind and compares all three sides", async () => {
    mockCommands({ ask_in_discussion: () => threeSides });
    const user = renderPanel();

    await ask(user, "Что заказчик требует о конфиденциальности?");

    const footnote = (await screen.findAllByRole("button", { name: "Сноска 1: документация заказчика" }))[0];
    expect(footnote).toHaveClass("footnote--client");
    expect(screen.getAllByRole("button", { name: "Сноска 2: документация" })).not.toHaveLength(0);
    expect(screen.getAllByRole("button", { name: "Сноска 3: код" })).not.toHaveLength(0);
    expect(
      screen.getByText("Сверка: документация заказчика [1] ↔ документация [2] ↔ код [3]"),
    ).toBeInTheDocument();
    const cited = screen.getByRole("button", { name: /^\[1\] Документация заказчика/ }).closest("li")!;
    expect(cited).toHaveClass("citation--client");
    expect(within(cited).getByText("документация заказчика")).toHaveClass("kind-badge--client");
  });

  it("compares the client's documentation with code when the answer leans on just these two", async () => {
    mockCommands({ ask_in_discussion: () => ({ ...threeSides, citations: [threeSides.citations[0], threeSides.citations[2]] }) });
    const user = renderPanel();

    await ask(user, "Что заказчик требует о конфиденциальности?");

    expect(await screen.findByText("Сверка: документация заказчика [1] ↔ код [3]")).toBeInTheDocument();
  });

  it("compares nothing when the answer leans on the client's documentation alone", async () => {
    mockCommands({ ask_in_discussion: () => ({ ...threeSides, citations: [threeSides.citations[0]] }) });
    const user = renderPanel();

    await ask(user, "Что заказчик требует о конфиденциальности?");

    await screen.findAllByRole("button", { name: "Сноска 1: документация заказчика" });
    expect(screen.queryByText(/^Сверка:/)).not.toBeInTheDocument();
  });

  it("opens the client's document with the requirement marked", async () => {
    const calls = mockCommands({
      ask_in_discussion: () => threeSides,
      open_citation: () => ({
        path: "docs/client/project.md",
        kind: "client",
        page: null,
        before: "# Общие требования\n\n- **",
        marked: "NFR-003** Документы уходят в блокнот только с разрешения",
        after: ".\n",
      }),
    });
    const user = renderPanel();
    await ask(user, "Что заказчик требует о конфиденциальности?");

    await user.click((await screen.findAllByRole("button", { name: "Сноска 1: документация заказчика" }))[0]);

    const dialog = await screen.findByRole("dialog", { name: "docs/client/project.md" });
    expect(calls).toContainEqual({
      cmd: "open_citation",
      args: {
        root: "D:\\LivingDocs",
        package: "Документация заказчика",
        citedText: "NFR-003 Документы уходят в блокнот только с разрешения.",
      },
    });
    const marked = Array.from(dialog.querySelectorAll("mark"), (mark) => mark.textContent).join("");
    expect(marked).toBe("NFR-003 Документы уходят в блокнот только с разрешения");
    expect(within(dialog).getByText("документация заказчика")).toHaveClass("kind-badge--client");
  });

  it("signs a citation of a client PDF with its file and page and opens that page with the quote marked", async () => {
    const brief = "docs/client/originals/2026-11-11-brief.pdf";
    const calls = mockCommands({
      ask_in_discussion: () => ({
        answer: "Отчёт пишется на русском [1].",
        citations: [
          {
            number: 1,
            package: "Документация заказчика",
            kind: "client",
            commit: "abc1234",
            built_at: "2026-11-16 10:00 +02:00",
            cited_text: "Отчёт о несоответствиях пишется на",
            page: { path: brief, page: 2 },
          },
        ],
      }),
      open_citation: () => ({
        path: brief,
        kind: "client",
        page: 2,
        before: "Вторая страница брифа.\n\n",
        marked: "Отчёт о несоответствиях пишется на\nрусском",
        after: ".",
      }),
    });
    const user = renderPanel();
    await ask(user, "На каком языке отчёт?");

    const footnote = (await screen.findAllByRole("button", { name: "Сноска 1: документация заказчика" }))[0];
    expect(footnote).toHaveAttribute("title", "2026-11-11-brief.pdf, стр. 2 — открыть");
    expect(
      screen.getByRole("button", { name: "[1] 2026-11-11-brief.pdf, стр. 2 · коммит abc1234 · 2026-11-16 10:00 +02:00" }),
    ).toBeInTheDocument();
    await user.click(footnote);

    const dialog = await screen.findByRole("dialog", { name: `${brief}, стр. 2` });
    expect(within(dialog).getByText(`${brief}, стр. 2`)).toBeInTheDocument();
    expect(dialog.querySelector("mark")).toHaveTextContent("Отчёт о несоответствиях пишется на русском");
    expect(calls).toContainEqual({
      cmd: "open_citation",
      args: { root: "D:\\LivingDocs", package: "Документация заказчика", citedText: "Отчёт о несоответствиях пишется на" },
    });
  });

  it("opens the cited file in a dialog with the citation marked, and closes it", async () => {
    const calls = mockCommands({
      ask_in_discussion: () => comparison,
      open_citation: () => ({
        path: "crates/livingdocs-core/src/manifest.rs",
        kind: "code",
        page: null,
        before: "pub struct PackageEntry {\n    ",
        marked: "pub commit: Option<String>",
        after: ",\n}\n",
      }),
    });
    const user = renderPanel();
    await ask(user, "Где расходится?");

    await user.click((await screen.findAllByRole("button", { name: "Сноска 2: код" }))[0]);

    const dialog = await screen.findByRole("dialog", { name: "crates/livingdocs-core/src/manifest.rs" });
    expect(calls).toContainEqual({
      cmd: "open_citation",
      args: { root: "D:\\LivingDocs", package: "Код: crates/livingdocs-core", citedText: "pub commit: Option<String>," },
    });
    expect(dialog.querySelector("mark")).toHaveTextContent("pub commit: Option<String>");
    expect(dialog).toHaveTextContent("код");

    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("says when the cited fragment is no longer in the file", async () => {
    mockCommands({
      ask_in_discussion: () => comparison,
      open_citation: () => ({ path: "CONTEXT.md", kind: "docs", page: null, before: "# Новый глоссарий\n", marked: null, after: "" }),
    });
    const user = renderPanel();
    await ask(user, "Где расходится?");

    await user.click((await screen.findAllByRole("button", { name: "Сноска 1: документация" }))[0]);

    const dialog = await screen.findByRole("dialog", { name: "CONTEXT.md" });
    expect(dialog).toHaveTextContent("Файл изменился после синхронизации — фрагмент не найден");
    expect(dialog).toHaveTextContent("Манифест — запись о последней синхронизации.");
  });
});

const report: MismatchReport = {
  started_at: "2026-11-16T18:34:00+02:00",
  commit: "7f1da4bc0ffee",
  pairs: [
    {
      left: "client",
      right: "tech_docs",
      state: "checked",
      items: [
        {
          number: 1,
          kind: "unimplemented",
          text: "**Требование без реализации**: отчёт должен сохраняться в проекте [1].",
          places: [
            {
              layer: "client",
              package: "Документация заказчика",
              path: "docs/client/F-001.md",
              line_from: 3,
              line_to: 4,
              cited_text: "REQ-001. Отчёт сохраняется в docs/mismatches.",
              footnotes: [1],
            },
          ],
        },
        { number: 2, kind: null, text: "Странность без сносок.", places: [] },
      ],
    },
    { left: "client", right: "code", state: "no_mismatches" },
    { left: "tech_docs", right: "code", state: "not_checked", missing: "code" },
  ],
};

const saved: SavedReport = { path: "docs/mismatches/2026-11-16-1834.md", report };

const analyzeButton = () => screen.getByRole("button", { name: "Найти несоответствия" });
const noAnalyzeButton = () => screen.queryByRole("button", { name: "Найти несоответствия" });
const card = () => screen.findByRole("region", { name: "Отчёт о несоответствиях" });

describe("ChatPanel mismatch analysis", () => {
  afterEach(() => {
    vi.useRealTimers();
  });

  it("offers the analysis in place of the prepared question and says what it costs", () => {
    mockCommands({});
    renderPanel();

    expect(analyzeButton()).toBeEnabled();
    expect(analyzeButton()).toHaveAccessibleDescription("3 вопроса блокноту");
    expect(screen.queryByRole("button", { name: "Где документация расходится с кодом?" })).not.toBeInTheDocument();
  });

  it("shows the analysis under way, then the report card in the chat with the path of its file", async () => {
    let finish: (value: SavedReport) => void = () => {};
    const calls = mockCommands({ analyze: () => new Promise<SavedReport>((resolve) => (finish = resolve)) });
    const user = renderPanel();

    await user.click(analyzeButton());

    expect(await screen.findByText("Идёт анализ…")).toBeInTheDocument();
    expect(screen.getByText("Анализ…")).toBeInTheDocument();
    expect(noAnalyzeButton()).not.toBeInTheDocument();
    expect(calls).toContainEqual({ cmd: "analyze", args: { root: "D:\\LivingDocs" } });
    finish(saved);

    const shown = await card();
    expect(shown).toHaveTextContent("2026-11-16 18:34");
    expect(shown).toHaveTextContent("коммит 7f1da4b");
    expect(shown).toHaveTextContent("docs/mismatches/2026-11-16-1834.md");
    expect(screen.queryByText("Анализ…")).not.toBeInTheDocument();
    const clientDocs = within(shown).getByRole("region", { name: "документация заказчика ↔ техническая документация" });
    const first = within(clientDocs).getByRole("group", { name: "Требование без реализации" });
    expect(first.textContent!.split("Требование без реализации")).toHaveLength(2);
    expect(first).toHaveTextContent("Отчёт должен сохраняться в проекте.");
    const side = within(first).getByRole("region", { name: "документация заказчика" });
    expect(side).toHaveTextContent("F-001.md");
    expect(within(side).getByRole("button", { name: "docs/client/F-001.md:3–4 — открыть" })).toHaveTextContent(
      "REQ-001. Отчёт сохраняется в docs/mismatches.",
    );
    expect(within(first).getByRole("region", { name: "техническая документация" })).toHaveTextContent("Соответствующей строки нет");
    const second = within(clientDocs).getByRole("group", { name: "Несоответствие" });
    expect(second).toHaveTextContent("Странность без сносок.");
    expect(second).toHaveTextContent("без точных строк");
    expect(within(shown).getByRole("region", { name: "документация заказчика ↔ код" })).toHaveTextContent(
      "несоответствий нет",
    );
    expect(within(shown).getByRole("region", { name: "техническая документация ↔ код" })).toHaveTextContent(
      "не проверена: нет кода",
    );
    expect(analyzeButton()).toBeEnabled();
  });

  it("opens a place of an item with its quote marked", async () => {
    const calls = mockCommands({
      analyze: () => saved,
      open_citation: () => ({
        path: "docs/client/F-001.md",
        kind: "client",
        page: null,
        before: "# F-001\n\nREQ-001. ",
        marked: "Отчёт сохраняется в docs/mismatches.",
        after: "\n",
      }),
    });
    const user = renderPanel();
    await user.click(analyzeButton());

    await user.click(within(await card()).getByRole("button", { name: "docs/client/F-001.md:3–4 — открыть" }));

    const dialog = await screen.findByRole("dialog", { name: "docs/client/F-001.md" });
    expect(calls).toContainEqual({
      cmd: "open_citation",
      args: {
        root: "D:\\LivingDocs",
        package: "Документация заказчика",
        citedText: "REQ-001. Отчёт сохраняется в docs/mismatches.",
      },
    });
    expect(dialog.querySelector("mark")).toHaveTextContent("Отчёт сохраняется в docs/mismatches.");
  });

  it("labels a place in a client PDF with its file and page", async () => {
    const onPdf: SavedReport = {
      ...saved,
      report: {
        ...report,
        pairs: [
          {
            left: "client",
            right: "tech_docs",
            state: "checked",
            items: [
              {
                number: 1,
                kind: "unimplemented",
                text: "Язык отчёта задан в брифе [1].",
                places: [
                  {
                    layer: "client",
                    package: "Документация заказчика",
                    path: "docs/client/originals/2026-11-11-brief.pdf",
                    line_from: 3,
                    line_to: 4,
                    page: 2,
                    cited_text: "Отчёт о несоответствиях пишется на русском",
                    footnotes: [1],
                  },
                ],
              },
            ],
          },
        ],
      },
    };
    mockCommands({ analyze: () => onPdf });
    const user = renderPanel();

    await user.click(analyzeButton());

    expect(
      within(await card()).getByRole("button", { name: "docs/client/originals/2026-11-11-brief.pdf, стр. 2 — открыть" }),
    ).toBeInTheDocument();
  });

  it("keeps two places on one page of a client PDF apart", async () => {
    const errors = vi.spyOn(console, "error").mockImplementation(() => {});
    const onPage: Place = {
      layer: "client",
      package: "Документация заказчика",
      path: "docs/client/originals/2026-11-11-brief.pdf",
      line_from: 3,
      line_to: 4,
      page: 2,
      cited_text: "Отчёт о несоответствиях пишется на русском",
      footnotes: [1],
    };
    const twoOnPage: SavedReport = {
      ...saved,
      report: {
        ...report,
        pairs: [
          {
            left: "client",
            right: "tech_docs",
            state: "checked",
            items: [
              {
                number: 1,
                kind: "unimplemented",
                text: "Язык отчёта задан в брифе [1] и повторён ниже [3].",
                places: [onPage, { ...onPage, line_from: 10, line_to: 12, cited_text: "Язык — русский", footnotes: [3] }],
              },
            ],
          },
        ],
      },
    };
    mockCommands({ analyze: () => twoOnPage });
    const user = renderPanel();

    await user.click(analyzeButton());

    const shown = await card();
    const places = within(shown).getAllByRole("button", { name: "docs/client/originals/2026-11-11-brief.pdf, стр. 2 — открыть" });
    expect(places.map((one) => one.textContent)).toEqual([
      expect.stringContaining("Отчёт о несоответствиях пишется на русском"),
      expect.stringContaining("Язык — русский"),
    ]);
    const logged = errors.mock.calls.flat().map(String);
    errors.mockRestore();
    expect(logged.filter((line) => line.includes("same key"))).toEqual([]);
  });

  it("leaves the notebook's footnotes out of the card: the places are quoted beside it", async () => {
    const cited: Place = {
      layer: "client",
      package: "Документация заказчика",
      path: "docs/client/F-001.md",
      line_from: 3,
      line_to: 4,
      cited_text: "REQ-001. Отчёт сохраняется в docs/mismatches.",
      footnotes: [],
    };
    const older: SavedReport = {
      ...saved,
      report: {
        ...report,
        pairs: [
          {
            left: "client",
            right: "tech_docs",
            state: "checked",
            items: [
              {
                number: 1,
                kind: "unimplemented",
                text: "Отчёт должен сохраняться [2], а держится в окне [3] и только там [5].",
                places: [
                  { ...cited, footnotes: [2, 5] },
                  { ...cited, layer: "tech_docs", path: "CONTEXT.md", line_from: 4, line_to: 4 },
                ],
              },
            ],
          },
        ],
      },
    };
    mockCommands({ analyze: () => older });
    const user = renderPanel();

    await user.click(analyzeButton());

    const shown = await card();
    expect(shown).toHaveTextContent("Отчёт должен сохраняться, а держится в окне и только там.");
    expect(shown).not.toHaveTextContent(/\[\d/);
    expect(within(shown).getByRole("button", { name: "docs/client/F-001.md:3–4 — открыть" })).toBeInTheDocument();
    expect(within(shown).getByRole("button", { name: "CONTEXT.md:4 — открыть" })).toBeInTheDocument();
  });

  it("shows the step the analysis stopped at and why, and no card", async () => {
    const failure: CommandError = {
      kind: "provider",
      message:
        "Анализ остановился на шаге «вопрос 2 из 3: документация заказчика ↔ код»: Блокнот недоступен: Gemini Notebook исчерпал лимит генерации. Попробуйте снова через несколько часов",
    };
    mockCommands({
      analyze: () => {
        throw failure;
      },
    });
    const user = renderPanel();

    await user.click(analyzeButton());

    expect(await screen.findByRole("alert")).toHaveTextContent(failure.message);
    expect(screen.queryByRole("region", { name: "Отчёт о несоответствиях" })).not.toBeInTheDocument();
    expect(analyzeButton()).toBeEnabled();
  });

  it("shows the step of the analysis in words in place of the button as it moves on", async () => {
    vi.useFakeTimers();
    let step: string | null = null;
    let finish: (value: SavedReport) => void = () => {};
    mockCommands({
      analyze: () => new Promise<SavedReport>((resolve) => (finish = resolve)),
      analysis_state: (): AnalysisState => (step === null ? IDLE : { state: "running", step, stage: "generating" }),
    });
    render(<ChatPanel chat="c1" root={"D:\\LivingDocs"} provider="fake" />);
    await act(async () => {});

    step = "синхронизация";
    fireEvent.click(analyzeButton());
    await act(async () => {});
    expect(screen.getByText("Анализ: синхронизация")).toBeInTheDocument();

    for (const next of ["вопрос 2 из 3: документация заказчика ↔ код", "точные строки", "запись отчёта"]) {
      step = next;
      await act(async () => {
        vi.advanceTimersByTime(1_000);
      });
      await act(async () => {});
      expect(screen.getByText(`Анализ: ${next}`)).toBeInTheDocument();
      expect(noAnalyzeButton()).not.toBeInTheDocument();
    }

    step = null;
    await act(async () => finish(saved));
    expect(screen.getByRole("region", { name: "Отчёт о несоответствиях" })).toBeInTheDocument();
    expect(screen.queryByText(/^Анализ: /)).not.toBeInTheDocument();
    expect(analyzeButton()).toBeEnabled();
  });

  it("names the package that did not build in its pairs and the files the sync left out", async () => {
    const withFailures: SavedReport = {
      ...saved,
      report: {
        ...report,
        pairs: [
          {
            left: "client",
            right: "tech_docs",
            state: "package_failed",
            layer: "client",
            package: "Документация заказчика",
            reason: "docs/client/F-002.md не в кодировке UTF-8",
          },
        ],
        warnings: [
          {
            package: "Документация заказчика",
            text: "docs/client/originals/scan.pdf — нет текстового слоя, файл пропущен",
          },
        ],
      },
    };
    mockCommands({ analyze: () => withFailures });
    const user = renderPanel();

    await user.click(analyzeButton());

    const shown = await card();
    expect(within(shown).getByRole("region", { name: "документация заказчика ↔ техническая документация" })).toHaveTextContent(
      "не проверена: пакет «Документация заказчика» не собран — docs/client/F-002.md не в кодировке UTF-8",
    );
    expect(within(shown).getByRole("region", { name: "Предупреждения синхронизации" })).toHaveTextContent(
      "«Документация заказчика»: docs/client/originals/scan.pdf — нет текстового слоя, файл пропущен",
    );
  });

  it("drops the earlier report once a new analysis brings its own", async () => {
    const fresh: SavedReport = { ...saved, path: "docs/mismatches/2026-11-21-0117.md" };
    mockCommands({ latest_report: () => saved, analyze: () => fresh });
    const user = renderPanel();
    await card();

    await user.click(analyzeButton());

    expect(await screen.findByText("docs/mismatches/2026-11-21-0117.md")).toBeInTheDocument();
    expect(screen.queryByText("Последний отчёт")).not.toBeInTheDocument();
    expect(screen.getAllByRole("region", { name: "Отчёт о несоответствиях" })).toHaveLength(1);
  });

  it("shows the latest report of the project on opening it, with the path of its file", async () => {
    const calls = mockCommands({ latest_report: () => saved });
    renderPanel();

    const shown = await card();

    expect(shown).toHaveTextContent("docs/mismatches/2026-11-16-1834.md");
    expect(within(shown).getByRole("button", { name: "docs/client/F-001.md:3–4 — открыть" })).toBeInTheDocument();
    expect(calls).toContainEqual({ cmd: "latest_report", args: { root: "D:\\LivingDocs" } });
    expect(calls.filter((call) => call.cmd === "analyze")).toEqual([]);
    expect(analyzeButton()).toBeEnabled();
  });

  it("marks the commit of a report whose sync sent uncommitted edits as the packages mark theirs", async () => {
    mockCommands({ latest_report: () => ({ ...saved, report: { ...report, uncommitted: true } }) });
    renderPanel();

    expect(await card()).toHaveTextContent("коммит 7f1da4b + незакоммиченные правки");
  });

  it("shows the commit of a report saved before edits were noted without the mark", async () => {
    mockCommands({ latest_report: () => saved });
    renderPanel();

    const shown = await card();

    expect(shown).toHaveTextContent("коммит 7f1da4b");
    expect(shown).not.toHaveTextContent("незакоммиченные правки");
  });

  it("says which report file could not be read", async () => {
    const failure: CommandError = {
      kind: "internal",
      message: "Отчёт docs/mismatches/2026-11-16-1834.json не прочитан: EOF while parsing an object at line 1 column 1",
    };
    mockCommands({
      latest_report: () => {
        throw failure;
      },
    });
    renderPanel();

    expect(await screen.findByRole("alert")).toHaveTextContent(failure.message);
  });

  it("finds an analysis still running after a reload, shows its step, then its report once it ends", async () => {
    vi.useFakeTimers();
    let running = true;
    mockCommands({
      analysis_state: (): AnalysisState =>
        running ? { state: "running", step: "вопрос 2 из 3: документация заказчика ↔ код", stage: "generating" } : IDLE,
      latest_report: () => (running ? null : saved),
    });
    render(<ChatPanel chat="c1" root={"D:\\LivingDocs"} provider="fake" />);
    await act(async () => {});
    await act(async () => {});

    expect(screen.getByText("Анализ: вопрос 2 из 3: документация заказчика ↔ код")).toBeInTheDocument();
    expect(noAnalyzeButton()).not.toBeInTheDocument();

    running = false;
    await act(async () => {
      vi.advanceTimersByTime(1_000);
    });
    await act(async () => {});
    await act(async () => {});

    expect(screen.getByRole("region", { name: "Отчёт о несоответствиях" })).toHaveTextContent(
      "docs/mismatches/2026-11-16-1834.md",
    );
    expect(screen.queryByText(/^Анализ: /)).not.toBeInTheDocument();
    expect(analyzeButton()).toBeEnabled();
  });

  it("keeps the analysis off without consent and says why, and while a sync runs", () => {
    mockCommands({});
    const { rerender } = render(<ChatPanel chat="c1" root={"D:\\LivingDocs"} provider="notebooklm" consentMissing />);

    expect(analyzeButton()).toBeDisabled();
    expect(analyzeButton()).toHaveAccessibleDescription(
      "3 вопроса блокноту Анализ недоступен: отправка в Gemini Notebook не разрешена для этого проекта.",
    );

    rerender(<ChatPanel chat="c1" root={"D:\\LivingDocs"} provider="notebooklm" syncing />);
    expect(analyzeButton()).toBeDisabled();
  });

  it("shows the step and reason of an analysis that failed before the reload, with the earlier report under it", async () => {
    const message =
      "Анализ остановился на шаге «вопрос 2 из 3: документация заказчика ↔ код»: Блокнот недоступен: Gemini Notebook исчерпал лимит генерации. Попробуйте снова через несколько часов";
    mockCommands({
      latest_report: () => saved,
      analysis_state: (): AnalysisState => ({ state: "failed", kind: "provider", message }),
    });
    renderPanel();

    const shown = await card();
    const stopped = await screen.findByRole("alert");

    expect(stopped).toHaveTextContent(message);
    expect(stopped.compareDocumentPosition(shown) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(analyzeButton()).toBeEnabled();
  });

  it("shows a kept failure for want of a sync as the hint to sync first, as the chat does", async () => {
    const message =
      "Анализ остановился на шаге «вопрос 1 из 3: документация заказчика ↔ техническая документация»: Проект ещё не синхронизирован — дождитесь «Знания актуальны» в шапке чата";
    mockCommands({ analysis_state: (): AnalysisState => ({ state: "failed", kind: "not_synced", message }) });
    renderPanel();

    expect(await screen.findByText(message)).toHaveClass("chat-hint");
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("does not bring back a failure that the analysis started since has cleared", async () => {
    const answers: Array<(found: AnalysisState) => void> = [];
    mockCommands({
      analysis_state: () => new Promise<AnalysisState>((resolve) => answers.push(resolve)),
      analyze: () => new Promise<SavedReport>(() => {}),
    });
    render(<ChatPanel chat="c1" root={PROJECT} provider="fake" />);

    fireEvent.click(analyzeButton());
    await act(async () => answers[0]({ state: "failed", kind: "provider", message: "Прежний сбой анализа" }));

    expect(screen.queryByText("Прежний сбой анализа")).not.toBeInTheDocument();
  });
});

const PROJECT = "D:\\LivingDocs";
const OTHER = "D:\\Other";
const BUSY: CommandError = { kind: "busy", message: "Синхронизация или анализ уже идут — дождитесь итога" };

describe("ChatPanel analysis of another folder", () => {
  afterEach(() => {
    vi.useRealTimers();
  });

  async function settle() {
    await act(async () => {});
    await act(async () => {});
  }

  it("shows a running analysis only in its folder, refuses another as busy, and shows the step again back home", async () => {
    vi.useFakeTimers();
    mockCommands({
      analysis_state: ({ root }): AnalysisState =>
        root === PROJECT ? { state: "running", step: "точные строки", stage: "saving" } : IDLE,
      analyze: () => {
        throw BUSY;
      },
    });
    const { rerender } = render(<ChatPanel chat="c1" root={PROJECT} provider="fake" />);
    await settle();
    expect(screen.getByText("Анализ: точные строки")).toBeInTheDocument();

    rerender(<ChatPanel chat="c1" root={OTHER} provider="fake" />);
    await settle();
    expect(screen.queryByText(/^Анализ/)).not.toBeInTheDocument();
    expect(analyzeButton()).toBeEnabled();
    fireEvent.click(analyzeButton());
    await settle();
    expect(screen.getByRole("alert")).toHaveTextContent(BUSY.message);

    rerender(<ChatPanel chat="c1" root={PROJECT} provider="fake" />);
    await settle();
    expect(screen.getByText("Анализ: точные строки")).toBeInTheDocument();
  });

  it("frees the button in another folder while this window's analysis runs on, and shows its step back home", async () => {
    vi.useFakeTimers();
    let started = false;
    mockCommands({
      analyze: () => {
        started = true;
        return new Promise<SavedReport>(() => {});
      },
      analysis_state: ({ root }): AnalysisState =>
        started && root === PROJECT
          ? { state: "running", step: "вопрос 1 из 3: документация заказчика ↔ техническая документация", stage: "generating" }
          : IDLE,
    });
    const { rerender } = render(<ChatPanel chat="c1" root={PROJECT} provider="fake" />);
    await settle();
    fireEvent.click(analyzeButton());
    await settle();

    rerender(<ChatPanel chat="c1" root={OTHER} provider="fake" />);
    await settle();
    expect(screen.queryByText(/^Анализ/)).not.toBeInTheDocument();
    expect(analyzeButton()).toBeEnabled();

    rerender(<ChatPanel chat="c1" root={PROJECT} provider="fake" />);
    await settle();
    expect(
      screen.getByText("Анализ: вопрос 1 из 3: документация заказчика ↔ техническая документация"),
    ).toBeInTheDocument();
  });

  it("waits for this window's analysis to answer, not the poll, after a refused try in another folder", async () => {
    vi.useFakeTimers();
    let finish: (value: SavedReport) => void = () => {};
    let started = false;
    let done = false;
    mockCommands({
      analyze: ({ root }) => {
        if (root === OTHER) throw BUSY;
        started = true;
        return new Promise<SavedReport>((resolve) => (finish = resolve));
      },
      analysis_state: ({ root }): AnalysisState =>
        root === PROJECT && started && !done ? { state: "running", step: "точные строки", stage: "saving" } : IDLE,
      latest_report: ({ root }) => (root === PROJECT && done ? saved : null),
    });
    const { rerender } = render(<ChatPanel chat="c1" root={PROJECT} provider="fake" />);
    await settle();
    fireEvent.click(analyzeButton());
    await settle();
    rerender(<ChatPanel chat="c1" root={OTHER} provider="fake" />);
    await settle();
    fireEvent.click(analyzeButton());
    await settle();
    rerender(<ChatPanel chat="c1" root={PROJECT} provider="fake" />);
    await settle();

    done = true;
    await act(async () => {
      vi.advanceTimersByTime(1_000);
    });
    await settle();
    expect(screen.queryByText("Последний отчёт")).not.toBeInTheDocument();
    expect(screen.getByText("Идёт анализ…")).toBeInTheDocument();

    await act(async () => finish(saved));
    await settle();
    expect(screen.getAllByRole("region", { name: "Отчёт о несоответствиях" })).toHaveLength(1);
  });

  it("shows the failure of this window's analysis once after a trip to another folder", async () => {
    vi.useFakeTimers();
    const failure: CommandError = { kind: "provider", message: "Анализ остановился на шаге «точные строки»: сбой блокнота" };
    let fail: (error: CommandError) => void = () => {};
    let failed = false;
    mockCommands({
      analyze: () => new Promise<SavedReport>((_, reject) => (fail = reject)),
      analysis_state: ({ root }): AnalysisState => (root === PROJECT && failed ? { state: "failed", ...failure } : IDLE),
    });
    const { rerender } = render(<ChatPanel chat="c1" root={PROJECT} provider="fake" />);
    await settle();
    fireEvent.click(analyzeButton());
    await settle();
    rerender(<ChatPanel chat="c1" root={OTHER} provider="fake" />);
    await settle();

    failed = true;
    await act(async () => fail(failure));
    rerender(<ChatPanel chat="c1" root={PROJECT} provider="fake" />);
    await settle();

    expect(screen.getAllByText(failure.message)).toHaveLength(1);
  });

  it("keeps the open folder's latest report when the analysis of another folder ends", async () => {
    let finish: (value: SavedReport) => void = () => {};
    const otherLatest: SavedReport = { ...saved, path: "docs/mismatches/2026-11-20-0900.md" };
    mockCommands({
      analyze: () => new Promise<SavedReport>((resolve) => (finish = resolve)),
      latest_report: ({ root }) => (root === OTHER ? otherLatest : null),
    });
    const user = userEvent.setup();
    const { rerender } = render(<ChatPanel chat="c1" root={PROJECT} provider="fake" />);
    await user.click(analyzeButton());
    rerender(<ChatPanel chat="c1" root={OTHER} provider="fake" />);
    expect(await screen.findByText("Последний отчёт")).toBeInTheDocument();

    await act(async () => finish(saved));

    expect(screen.getByText("Последний отчёт")).toBeInTheDocument();
    expect(screen.getByText("docs/mismatches/2026-11-20-0900.md")).toBeInTheDocument();
  });
});

const FIRST_AT = "2026-11-26T19:00:00+02:00";
const SECOND_AT = "2026-11-26T19:05:00+02:00";

const kept: Discussion = {
  remarks: [
    { kind: "question", text: "Почему ядро на Rust?", citations: [], at: FIRST_AT },
    { kind: "answer", text: decision.answer, citations: decision.citations, at: FIRST_AT },
    { kind: "question", text: "Кто выбрал Rust?", citations: [], at: SECOND_AT },
    { kind: "answer", text: "Автор проекта [1].", citations: decision.citations, at: SECOND_AT },
  ],
};

const DAMAGED: CommandError = {
  kind: "internal",
  message: "Ошибка обсуждения: обсуждение C:\\discussions\\fake\\ab.json повреждено: EOF while parsing",
};

describe("ChatPanel discussion", () => {
  it("shows the project's kept discussion on opening it, and its footnotes open the cited file", async () => {
    const calls = mockCommands({
      discussion: () => kept,
      open_citation: () => ({ path: "docs/adr/0001.md", kind: "docs", page: null, before: "", marked: decision.citations[0].cited_text, after: "" }),
    });
    const user = renderPanel();

    expect(await screen.findByText("Кто выбрал Rust?")).toBeInTheDocument();
    expect(screen.getByText("Почему ядро на Rust?")).toBeInTheDocument();
    expect(screen.getByText(/Автор проекта/)).toHaveTextContent("Автор проекта [1].");
    expect(screen.getAllByText("LivingDocs · Фейковый")).toHaveLength(2);
    expect(screen.queryByText(/Спросите о проекте/)).not.toBeInTheDocument();
    expect(calls).toContainEqual({ cmd: "discussion", args: { root: PROJECT, chat: "c1" } });

    await user.click(screen.getAllByRole("button", { name: "Сноска 1: документация" })[1]);

    expect(await screen.findByRole("dialog", { name: "docs/adr/0001.md" })).toBeInTheDocument();
    expect(calls).toContainEqual({
      cmd: "open_citation",
      args: { root: PROJECT, package: "Архитектурные решения", citedText: "Ядро на Rust, блокнот через notebooklm-py." },
    });
  });

  it("adds a question asked now after the kept ones", async () => {
    mockCommands({ discussion: () => kept, ask_in_discussion: () => ({ answer: "Так решено в ADR [1].", citations: decision.citations }) });
    const user = renderPanel();
    await screen.findByText("Кто выбрал Rust?");

    await ask(user, "Где это записано?");

    expect(await screen.findByText(/Так решено в ADR/)).toHaveTextContent("Так решено в ADR [1].");
    const questions = screen.getAllByText((_, element) => element?.classList.contains("chat-question") ?? false);
    expect(questions.map((question) => question.textContent)).toEqual([
      "Почему ядро на Rust?",
      "Кто выбрал Rust?",
      "Где это записано?",
    ]);
  });

  it("shows the discussion of the folder opened, not of the one before", async () => {
    mockCommands({ discussion: ({ root }) => (root === PROJECT ? kept : NO_DISCUSSION) });
    const { rerender } = render(<ChatPanel chat="c1" root={PROJECT} provider="fake" />);
    expect(await screen.findByText("Кто выбрал Rust?")).toBeInTheDocument();

    rerender(<ChatPanel chat="c1" root={OTHER} provider="fake" />);

    expect(await screen.findByText(/Спросите о проекте/)).toBeInTheDocument();
    expect(screen.queryByText("Кто выбрал Rust?")).not.toBeInTheDocument();
  });

  it("reads the discussion again when the provider changes", async () => {
    const calls = mockCommands({ discussion: () => NO_DISCUSSION });
    const { rerender } = render(<ChatPanel chat="c1" root={PROJECT} provider="fake" />);
    await screen.findByText(/Спросите о проекте/);

    rerender(<ChatPanel chat="c1" root={PROJECT} provider="notebooklm" />);
    await act(async () => {});

    expect(calls.filter((call) => call.cmd === "discussion")).toHaveLength(2);
  });

  it("shows a discussion that cannot be read in the chat", async () => {
    mockCommands({
      discussion: () => {
        throw DAMAGED;
      },
    });
    renderPanel();

    expect(await screen.findByRole("alert")).toHaveTextContent(DAMAGED.message);
    expect(screen.queryByText(/Спросите о проекте/)).not.toBeInTheDocument();
  });
});

describe("ChatPanel discussion while a question waits", () => {
  const asked = "Почему ядро на Rust?";
  const answered: ChatAnswer = { answer: "Ядро на Rust по выбору автора [1].", citations: decision.citations };
  const keptPair = (): Discussion["remarks"] => [
    { kind: "question", text: asked, citations: [], at: FIRST_AT },
    { kind: "answer", text: answered.answer, citations: answered.citations, at: FIRST_AT },
  ];
  const questionTexts = () =>
    screen.queryAllByText((_, element) => element?.classList.contains("chat-question") ?? false).map((q) => q.textContent);

  it("says nothing while the folder typed does not exist yet", async () => {
    mockCommands({
      discussion: () => {
        const error: CommandError = { kind: "root_not_found", message: "Папка проекта не найдена: Liv" };
        throw error;
      },
    });
    renderPanel();
    await act(async () => {});

    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(screen.getByText(/Спросите о проекте/)).toBeInTheDocument();
  });

  it("lets another folder ask while a question waits in this one", async () => {
    mockCommands({ ask_in_discussion: () => new Promise<ChatAnswer>(() => {}) });
    const user = userEvent.setup();
    const { rerender } = render(<ChatPanel chat="c1" root={PROJECT} provider="fake" />);
    await ask(user, asked);
    await screen.findByText("Блокнот думает…");

    rerender(<ChatPanel chat="c1" root={OTHER} provider="fake" />);
    await user.type(questionBox(), "Что такое пакет?");

    expect(askButton()).toBeEnabled();
  });

  it("keeps a question answered after its folder was read again before the answer was kept", async () => {
    const stored: Discussion["remarks"] = [];
    let reads = 0;
    let releaseRead: () => void = () => {};
    let releaseAnswer: () => void = () => {};
    mockCommands({
      discussion: ({ root }) => {
        if (root !== PROJECT) return NO_DISCUSSION;
        reads++;
        const snapshot: Discussion = { remarks: [...stored] };
        if (reads !== 2) return snapshot;
        return new Promise<Discussion>((resolve) => (releaseRead = () => resolve(snapshot)));
      },
      ask_in_discussion: () =>
        new Promise<ChatAnswer>((resolve) => {
          releaseAnswer = () => {
            stored.push(...keptPair());
            resolve(answered);
          };
        }),
    });
    const user = userEvent.setup();
    const { rerender } = render(<ChatPanel chat="c1" root={PROJECT} provider="fake" />);
    await ask(user, asked);
    rerender(<ChatPanel chat="c1" root={OTHER} provider="fake" />);
    rerender(<ChatPanel chat="c1" root={PROJECT} provider="fake" />);

    await act(async () => releaseAnswer());
    await act(async () => releaseRead());
    await act(async () => {});

    expect(questionTexts()).toEqual([asked]);
  });

  it("shows a question once when its folder is read after the answer was kept but before it came", async () => {
    const stored: Discussion["remarks"] = [];
    let reads = 0;
    let releaseRead: () => void = () => {};
    let releaseAnswer: () => void = () => {};
    mockCommands({
      discussion: ({ root }) => {
        if (root !== PROJECT) return NO_DISCUSSION;
        reads++;
        if (reads !== 2) return { remarks: [...stored] };
        return new Promise<Discussion>((resolve) => (releaseRead = () => resolve({ remarks: [...stored] })));
      },
      ask_in_discussion: () => new Promise<ChatAnswer>((resolve) => (releaseAnswer = () => resolve(answered))),
    });
    const user = userEvent.setup();
    const { rerender } = render(<ChatPanel chat="c1" root={PROJECT} provider="fake" />);
    await ask(user, asked);
    rerender(<ChatPanel chat="c1" root={OTHER} provider="fake" />);
    rerender(<ChatPanel chat="c1" root={PROJECT} provider="fake" />);

    stored.push(...keptPair());
    await act(async () => releaseRead());
    await act(async () => releaseAnswer());
    await act(async () => {});

    expect(questionTexts()).toEqual([asked]);
  });
});

const DRAFT: DocumentDraft = {
  path: "docs/decision.md",
  text: "# Решение\n\nОбсуждение хранит приложение.\n\n## Источники\n\n- [1] `CONTEXT.md:4-4` — техническая документация\n",
  base_hash: null,
  diff: [
    {
      kind: "added",
      old_start: 1,
      new_start: 1,
      lines: ["# Решение", "", "Обсуждение хранит приложение.", "", "## Источники", "", "- [1] `CONTEXT.md:4-4` — техническая документация"],
    },
  ],
  warnings: ["Блокнот отстаёт от проекта: после последней синхронизации есть новые коммиты"],
};

const UPDATE_PATH = "docs/client/features/F-002.md";
const TWIN_WARNING = "У файла есть PDF-двойник `docs/client/features/F-002.pdf` — он не обновится";
const UPDATE: DocumentDraft = {
  path: UPDATE_PATH,
  text: "# F-002\n\nСводка и обсуждение.\nДокумент обновляется по итогам.\nДифф перед записью.\n\nКонец.\n",
  base_hash: "a".repeat(64),
  diff: [
    { kind: "unchanged", old_start: 1, new_start: 1, lines: ["# F-002", "", "Сводка и обсуждение."] },
    { kind: "removed", old_start: 4, new_start: 4, lines: ["Документ пишется по итогам."] },
    { kind: "added", old_start: 5, new_start: 4, lines: ["Документ обновляется по итогам.", "Дифф перед записью."] },
    { kind: "unchanged", old_start: 5, new_start: 6, lines: ["", "Конец."] },
  ],
  warnings: [TWIN_WARNING],
};

const draftButton = () => screen.getByRole("button", { name: "Оформить документ" });
const draftDialog = () => screen.getByRole("dialog", { name: "Черновик: docs/decision.md" });
const draftPath = () => screen.getByLabelText("Путь документа");

/** Drafting needs a chat that keeps something, so these tests read one. */
const withKept = (handlers: Handlers = {}) => mockCommands({ discussion: () => kept, ...handlers });

async function enabledDraft() {
  await screen.findByText("Кто выбрал Rust?");
  return draftButton();
}

async function draftAt(user: ReturnType<typeof userEvent.setup>, path: string) {
  await user.click(await enabledDraft());
  await user.type(draftPath(), path);
  await user.click(screen.getByRole("button", { name: "Оформить" }));
}

describe("ChatPanel document from the discussion", () => {
  it("drafts a new document at the path typed and shows it whole with its warnings", async () => {
    let release: (draft: DocumentDraft) => void = () => {};
    const calls = withKept({ draft_document: () => new Promise((resolve) => (release = resolve)) });
    const user = renderPanel();

    await draftAt(user, "docs/decision.md");

    expect(await screen.findByText("Блокнот пишет документ…")).toBeInTheDocument();
    expect(draftButton()).toBeDisabled();
    expect(calls).toContainEqual({ cmd: "draft_document", args: { root: PROJECT, chat: "c1", path: "docs/decision.md" } });

    release(DRAFT);

    const dialog = await screen.findByRole("dialog", { name: "Черновик: docs/decision.md" });
    const added = within(dialog).getByRole("region", { name: "Добавлено" });
    expect(added).toHaveTextContent("## Источники");
    expect(added).toHaveTextContent("- [1] `CONTEXT.md:4-4` — техническая документация");
    expect(within(dialog).getByText(DRAFT.warnings[0])).toBeInTheDocument();
    expect(screen.queryByText("Блокнот пишет документ…")).not.toBeInTheDocument();
  });

  it("stops a draft from the feed's stop: the form keeps its path without an error and the feed is told (С2)", async () => {
    let refuse: (error: { kind: "cancelled"; message: string }) => void = () => {};
    const calls = withKept({
      draft_document: () => new Promise((_, reject) => (refuse = reject)),
      cancel_creation: () => {
        refuse({ kind: "cancelled", message: "Создание отменено" });
        return null;
      },
    });
    const onActions = vi.fn();
    const lastSet = () => onActions.mock.lastCall?.[0] as ActionSet | undefined;
    const user = userEvent.setup();
    render(<ChatPanel chat="c1" root={PROJECT} provider="fake" onActions={onActions} />);
    await screen.findByText("Кто выбрал Rust?");
    await vi.waitFor(() => expect(lastSet()?.actions.find((action) => action.kind === "doc")?.disabled).toBe(false));

    act(() => lastSet()!.actions.find((action) => action.kind === "doc")!.run());
    await user.type(draftPath(), "docs/decision.md");
    await user.click(screen.getByRole("button", { name: "Оформить" }));
    await vi.waitFor(() => expect(lastSet()?.creating?.stop).toBeDefined());
    await act(async () => lastSet()!.creating!.stop!());

    expect(calls).toContainEqual({ cmd: "cancel_creation", args: { root: PROJECT, kind: "draft" } });
    await vi.waitFor(() => expect(lastSet()?.notice).toMatchObject({ kind: "doc", told: "Создание отменено" }));
    expect(lastSet()?.creating).toBeNull();
    expect(draftPath()).toHaveValue("docs/decision.md");
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();

    await act(async () => lastSet()!.notice!.again());
    const drafts = calls.filter((call) => call.cmd === "draft_document");
    expect(drafts).toHaveLength(2);
    expect(drafts[1].args).toEqual({ root: PROJECT, chat: "c1", path: "docs/decision.md" });
    expect(lastSet()?.notice ?? null).toBeNull();

    await vi.waitFor(() => expect(lastSet()?.creating?.stop).toBeDefined());
    await act(async () => lastSet()!.creating!.stop!());
    await vi.waitFor(() => expect(lastSet()?.creating).toBeNull());
  });

  it("drops a stopped draft's notice once the form drafts again", async () => {
    let refuse: (error: { kind: "cancelled"; message: string }) => void = () => {};
    withKept({
      draft_document: () => new Promise((_, reject) => (refuse = reject)),
      cancel_creation: () => {
        refuse({ kind: "cancelled", message: "Создание отменено" });
        return null;
      },
    });
    const onActions = vi.fn();
    const lastSet = () => onActions.mock.lastCall?.[0] as ActionSet | undefined;
    const user = userEvent.setup();
    render(<ChatPanel chat="c1" root={PROJECT} provider="fake" onActions={onActions} />);
    await screen.findByText("Кто выбрал Rust?");
    await vi.waitFor(() => expect(lastSet()?.actions.find((action) => action.kind === "doc")?.disabled).toBe(false));
    act(() => lastSet()!.actions.find((action) => action.kind === "doc")!.run());
    await user.type(draftPath(), "docs/decision.md");
    await user.click(screen.getByRole("button", { name: "Оформить" }));
    await vi.waitFor(() => expect(lastSet()?.creating?.stop).toBeDefined());
    await act(async () => lastSet()!.creating!.stop!());
    await vi.waitFor(() => expect(lastSet()?.notice).toMatchObject({ kind: "doc" }));

    await user.click(screen.getByRole("button", { name: "Оформить" }));

    await vi.waitFor(() => expect(lastSet()?.creating?.stop).toBeDefined());
    expect(lastSet()?.notice ?? null).toBeNull();
    await act(async () => lastSet()!.creating!.stop!());
    await vi.waitFor(() => expect(lastSet()?.creating).toBeNull());
  });

  it("writes the draft, closes it, marks the feed and has the project's files read again", async () => {
    const calls = withKept({ draft_document: () => DRAFT, write_draft: () => null });
    const written = vi.fn();
    const user = userEvent.setup();
    render(<ChatPanel chat="c1" root={PROJECT} provider="fake" onDocumentWritten={written} />);

    await draftAt(user, "docs/decision.md");
    await user.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Записать" }));

    expect(calls).toContainEqual({ cmd: "write_draft", args: { root: PROJECT, chat: "c1", draft: DRAFT } });
    expect(await screen.findByText("docs/decision.md")).toBeInTheDocument();
    expect(screen.getByText(/Оформлен документ/)).toHaveTextContent("Оформлен документ docs/decision.md");
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(written).toHaveBeenCalledTimes(1);
  });

  it("keeps the draft open and says why when writing it is refused", async () => {
    const refused: CommandError = {
      kind: "refused",
      message: "docs/decision.md: файл изменился после оформления — оформите заново",
    };
    withKept({
      draft_document: () => DRAFT,
      write_draft: () => {
        throw refused;
      },
    });
    const user = renderPanel();

    await draftAt(user, "docs/decision.md");
    await user.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Записать" }));

    expect(await within(draftDialog()).findByRole("alert")).toHaveTextContent(refused.message);
    expect(screen.queryByText(/Оформлен документ/)).not.toBeInTheDocument();
  });

  it.each(["Доработать", "Отказаться"])("closes the draft on «%s» without writing it", async (button) => {
    const calls = withKept({ draft_document: () => DRAFT });
    const user = renderPanel();

    await draftAt(user, "docs/decision.md");
    await user.click(within(await screen.findByRole("dialog")).getByRole("button", { name: button }));

    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(calls.map((call) => call.cmd)).not.toContain("write_draft");
    expect(screen.queryByText(/Оформлен документ/)).not.toBeInTheDocument();
  });

  it("says why a path is refused and opens no draft", async () => {
    const refused: CommandError = {
      kind: "refused",
      message: "docs/client/originals/x.md: оригиналы заказчика в docs/client/originals не меняются",
    };
    withKept({
      draft_document: () => {
        throw refused;
      },
    });
    const user = renderPanel();

    await draftAt(user, "docs/client/originals/x.md");

    expect(await screen.findByRole("alert")).toHaveTextContent(refused.message);
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(draftPath()).toHaveValue("docs/client/originals/x.md");
  });

  it("offers the project's documents to rewrite and puts the chosen one into the path", async () => {
    const calls = withKept({ draftable_documents: () => ["docs/adr/0001-core.md", UPDATE_PATH] });
    const user = renderPanel();

    await user.click(await enabledDraft());
    const existing = await screen.findByRole("combobox", { name: "Существующий документ" });
    await screen.findByRole("option", { name: UPDATE_PATH });
    await user.selectOptions(existing, UPDATE_PATH);

    expect(draftPath()).toHaveValue(UPDATE_PATH);
    expect(calls).toContainEqual({ cmd: "draftable_documents", args: { root: PROJECT } });
  });

  it("shows the draft of a document there as its diff, unchanged lines folded, with the twin warning", async () => {
    const calls = withKept({
      draftable_documents: () => [UPDATE_PATH],
      draft_document: () => UPDATE,
      write_draft: () => null,
    });
    const user = renderPanel();

    await user.click(await enabledDraft());
    await user.selectOptions(await screen.findByRole("combobox", { name: "Существующий документ" }), UPDATE_PATH);
    await user.click(screen.getByRole("button", { name: "Оформить" }));

    const dialog = await screen.findByRole("dialog", { name: `Черновик: ${UPDATE_PATH}` });
    expect(within(dialog).getByText("обновление документа")).toBeInTheDocument();
    expect(within(dialog).getByText(TWIN_WARNING)).toBeInTheDocument();
    expect(within(dialog).getByRole("region", { name: "Удалено" })).toHaveTextContent("Документ пишется по итогам.");
    const added = within(dialog).getByRole("region", { name: "Добавлено" });
    expect(added).toHaveTextContent("Документ обновляется по итогам.");
    expect(added).toHaveTextContent("Дифф перед записью.");
    const folded = within(dialog).getByText("без изменений · 3 строки").closest("details");
    expect(folded).not.toHaveAttribute("open");
    expect(within(dialog).getByText("без изменений · 2 строки")).toBeInTheDocument();

    await user.click(within(dialog).getByRole("button", { name: "Записать" }));

    expect(calls).toContainEqual({ cmd: "write_draft", args: { root: PROJECT, chat: "c1", draft: UPDATE } });
    expect(await screen.findByText(/Оформлен документ/)).toHaveTextContent(`Оформлен документ ${UPDATE_PATH}`);
  });

  it("says the project's documents are being looked for while the list comes", async () => {
    withKept({ draftable_documents: () => new Promise<string[]>(() => {}) });
    const user = renderPanel();

    await user.click(await enabledDraft());

    expect(screen.getByRole("status")).toHaveTextContent("Ищу документы проекта…");
    expect(draftPath()).toBeEnabled();
  });

  it("says why the project's documents could not be listed and still takes a path", async () => {
    withKept({
      draftable_documents: () => {
        throw { kind: "manifest", message: "манифест повреждён" } satisfies CommandError;
      },
    });
    const user = renderPanel();

    await user.click(await enabledDraft());

    expect(await screen.findByRole("alert")).toHaveTextContent("Список документов не получен: манифест повреждён");
    await user.type(draftPath(), "docs/decision.md");
    expect(screen.getByRole("button", { name: "Оформить" })).toBeEnabled();
  });

  it("keeps drafting off without consent and says why", async () => {
    withKept({});
    render(<ChatPanel chat="c1" root={PROJECT} provider="notebooklm" consentMissing />);
    await screen.findByText("Кто выбрал Rust?");

    expect(draftButton()).toBeDisabled();
    expect(draftButton()).toHaveAccessibleDescription(
      "Оформление недоступно: отправка в Gemini Notebook не разрешена для этого проекта.",
    );
  });

  it("shows a document written earlier as a mark in the kept discussion, in its place", async () => {
    withKept({
      discussion: () => ({
        remarks: [
          ...kept.remarks.slice(0, 2),
          { kind: "document", text: "docs/decision.md", citations: [], at: SECOND_AT },
          ...kept.remarks.slice(2),
        ],
      }),
    });
    renderPanel();

    const mark = await screen.findByText(/Оформлен документ/);
    expect(mark).toHaveTextContent("Оформлен документ docs/decision.md");
    const follows = (earlier: Node, later: Node) =>
      (earlier.compareDocumentPosition(later) & Node.DOCUMENT_POSITION_FOLLOWING) !== 0;
    expect(follows(screen.getByText("Почему ядро на Rust?"), mark)).toBe(true);
    expect(follows(mark, screen.getByText("Кто выбрал Rust?"))).toBe(true);
  });
});

describe("ChatPanel discussion while a document is drafted", () => {

  it("shows the materials being prepared, then the plan, then the section the notebook writes", async () => {
    vi.useFakeTimers();
    try {
      let step: DiscussionStep | null = null;
      let release: (draft: DocumentDraft) => void = () => {};
      const calls = withKept({
        draft_document: () => new Promise<DocumentDraft>((resolve) => (release = resolve)),
        discussion_step: () => step,
      });
      render(<ChatPanel chat="c1" root={PROJECT} provider="fake" />);
      await act(async () => {});

      fireEvent.click(draftButton());
      await act(async () => {});
      fireEvent.change(draftPath(), { target: { value: "docs/decision.md" } });
      fireEvent.click(screen.getByRole("button", { name: "Оформить" }));
      await act(async () => {});
      expect(screen.getByText("Блокнот пишет документ…")).toBeInTheDocument();

      step = "materials";
      await act(async () => {
        vi.advanceTimersByTime(1_000);
      });
      await act(async () => {});
      expect(screen.getByText("Готовлю материалы для блокнота…")).toBeInTheDocument();
      expect(screen.queryByText("Блокнот пишет документ…")).not.toBeInTheDocument();

      step = "planning";
      await act(async () => {
        vi.advanceTimersByTime(1_000);
      });
      await act(async () => {});
      expect(screen.getByText("Блокнот составляет план…")).toBeInTheDocument();
      expect(screen.queryByText("Готовлю материалы для блокнота…")).not.toBeInTheDocument();

      step = "intro";
      await act(async () => {
        vi.advanceTimersByTime(1_000);
      });
      await act(async () => {});
      expect(screen.getByText("Блокнот пишет вступление…")).toBeInTheDocument();

      step = { section: { number: 2, of: 5 } };
      await act(async () => {
        vi.advanceTimersByTime(1_000);
      });
      await act(async () => {});
      expect(screen.getByText("Блокнот пишет раздел 2 из 5…")).toBeInTheDocument();
      expect(screen.queryByText("Блокнот составляет план…")).not.toBeInTheDocument();
      expect(calls).toContainEqual({ cmd: "discussion_step", args: { root: PROJECT } });

      step = null;
      await act(async () => release(DRAFT));
      const polls = calls.filter((call) => call.cmd === "discussion_step").length;
      await act(async () => {
        vi.advanceTimersByTime(3_000);
      });
      expect(calls.filter((call) => call.cmd === "discussion_step")).toHaveLength(polls);
      expect(screen.getByRole("dialog", { name: "Черновик: docs/decision.md" })).toBeInTheDocument();
    } finally {
      vi.useRealTimers();
    }
  });
});

const SUMMARY_WAIT = "Блокнот составляет сводку…";
const MATERIALS_WAIT = "Готовлю материалы для блокнота…";
const REPORT_MD = "docs/mismatches/2026-11-08-0346.md";
const REPORT_QUOTE = "REQ-001 не описан в решениях";
const REPORT_LINES = { from: 9, to: 10 };
const REPORT_FOOTNOTE = "Сноска 2: отчёт о несоответствиях";

/** A summary leaning on a decision [1] and on the latest report in the discussion materials [2]. */
function onTheReport(lines: { from: number; to: number } | null): ChatAnswer {
  return {
    answer: "REQ-001 не описан в решениях [2]. Ядро на Rust по выбору автора [1].",
    citations: [
      decision.citations[0],
      {
        number: 2,
        package: null,
        kind: null,
        commit: null,
        built_at: null,
        cited_text: REPORT_QUOTE,
        page: null,
        report: { path: REPORT_MD, lines },
      },
    ],
  };
}

const summaryButton = () => screen.getByRole("button", { name: "Сводка" });
const summaryMark = () => screen.queryByText("Сводка", { selector: ".chat-question" });

describe("ChatPanel picking up a summary or a draft it did not start (091)", () => {
  afterEach(() => {
    vi.useRealTimers();
  });

  /** A panel opened while the app may be creating something it was not asked for here. */
  async function openPanel(handlers: Handlers) {
    const calls = mockCommands(handlers);
    const onActions = vi.fn();
    const onCreated = vi.fn();
    render(<ChatPanel chat="c1" root={PROJECT} provider="fake" onActions={onActions} onCreated={onCreated} />);
    await act(async () => {});
    await act(async () => {});
    await act(async () => {});
    const lastSet = () => onActions.mock.lastCall?.[0] as ActionSet | undefined;
    return { calls, lastSet, onCreated };
  }

  async function nextPoll() {
    await act(async () => {
      vi.advanceTimersByTime(1_000);
    });
    await act(async () => {});
    await act(async () => {});
  }

  it("shows a summary running for the project as a card without a time, holds «Сводка», and stops it (С1, С1а, С3)", async () => {
    vi.useFakeTimers();
    let running = ["summary"];
    const { calls, lastSet } = await openPanel({
      creations_running: () => running,
      discussion_step: () => "asking",
      cancel_creation: () => {
        running = [];
        return null;
      },
      summarize_project: () => new Promise(() => {}),
    });

    expect(lastSet()?.creating).toMatchObject({ kind: "sum", stage: "generating", startedAt: null });
    expect(lastSet()?.creating?.stop).toBeDefined();
    expect(lastSet()?.actions.find((action) => action.kind === "sum")?.disabled).toBe(true);

    await act(async () => lastSet()!.creating!.stop!());
    expect(calls).toContainEqual({ cmd: "cancel_creation", args: { root: PROJECT, kind: "summary" } });
    expect(lastSet()?.notice).toMatchObject({ kind: "sum", told: "Создание отменено" });
    await nextPoll();
    expect(lastSet()?.creating).toBeNull();

    await act(async () => lastSet()!.notice!.again());
    expect(calls.filter((call) => call.cmd === "summarize_project")).toEqual([
      { cmd: "summarize_project", args: { root: PROJECT, chat: "c1" } },
    ]);
  });

  it("starts the summary again at once after stopping the one it picked up, before the app has unwound it", async () => {
    vi.useFakeTimers();
    const { calls, lastSet } = await openPanel({
      creations_running: () => ["summary"],
      cancel_creation: () => null,
      summarize_project: () => new Promise(() => {}),
    });

    await act(async () => lastSet()!.creating!.stop!());
    await act(async () => lastSet()!.notice!.again());

    expect(calls.filter((call) => call.cmd === "summarize_project")).toHaveLength(1);
  });

  it("picks up a draft still running after the summary it picked up ends, and shows the draft when it ends", async () => {
    vi.useFakeTimers();
    let running = ["summary", "draft"];
    const { lastSet } = await openPanel({
      discussion: () => kept,
      creations_running: () => running,
      finished_draft: () => (running.length === 0 ? DRAFT : null),
    });
    expect(lastSet()?.creating).toMatchObject({ kind: "sum" });

    running = ["draft"];
    await nextPoll();
    expect(lastSet()?.creating).toMatchObject({ kind: "doc", startedAt: null });
    expect(lastSet()?.creating?.stop).toBeDefined();

    running = [];
    await nextPoll();
    expect(lastSet()?.creating).toBeNull();
    expect(screen.getByRole("dialog", { name: "Черновик: docs/decision.md" })).toBeInTheDocument();
  });

  it("holds only what the panel's own draft holds while a picked-up draft runs: questions and the summary stay open", async () => {
    vi.useFakeTimers();
    const { lastSet } = await openPanel({ discussion: () => kept, creations_running: () => ["draft"] });

    expect(lastSet()?.creating).toMatchObject({ kind: "doc" });
    fireEvent.change(screen.getByLabelText("Вопрос"), { target: { value: "Что дальше?" } });
    expect(askButton()).toBeEnabled();
    expect(lastSet()?.actions.find((action) => action.kind === "sum")?.disabled).toBe(false);
    expect(lastSet()?.actions.find((action) => action.kind === "doc")?.disabled).toBe(true);
  });

  it("takes the card away once the summary it picked up ends, and has the feed read again (С1б)", async () => {
    vi.useFakeTimers();
    let running = ["summary"];
    const { lastSet, onCreated } = await openPanel({ creations_running: () => running });
    expect(lastSet()?.creating).toMatchObject({ kind: "sum" });

    running = [];
    await nextPoll();

    expect(lastSet()?.creating).toBeNull();
    expect(lastSet()?.notice ?? null).toBeNull();
    expect(onCreated).toHaveBeenCalledTimes(1);
    expect(lastSet()?.actions.find((action) => action.kind === "sum")?.disabled).toBe(false);
  });

  it("shows a draft running for the project as a card, holds «Документ», stops it and opens the form to start again (С2, С2а, С3)", async () => {
    vi.useFakeTimers();
    let running = ["draft"];
    const { calls, lastSet } = await openPanel({
      discussion: () => kept,
      creations_running: () => running,
      discussion_step: () => "planning",
      cancel_creation: () => {
        running = [];
        return null;
      },
    });

    expect(lastSet()?.creating).toMatchObject({ kind: "doc", stage: "generating", startedAt: null });
    expect(lastSet()?.actions.find((action) => action.kind === "doc")?.disabled).toBe(true);

    await act(async () => lastSet()!.creating!.stop!());
    expect(calls).toContainEqual({ cmd: "cancel_creation", args: { root: PROJECT, kind: "draft" } });
    expect(lastSet()?.notice).toMatchObject({ kind: "doc", told: "Создание отменено" });
    await nextPoll();
    expect(lastSet()?.creating).toBeNull();

    await act(async () => lastSet()!.notice!.again());
    expect(draftPath()).toBeInTheDocument();
    expect(calls.filter((call) => call.cmd === "draft_document")).toEqual([]);
  });

  it("shows the draft the app kept for this chat when the panel opens (С2б)", async () => {
    const { calls } = await openPanel({
      discussion: () => kept,
      finished_draft: (args) => ((args as { chat: string }).chat === "c1" ? DRAFT : null),
    });

    expect(screen.getByRole("dialog", { name: "Черновик: docs/decision.md" })).toBeInTheDocument();
    expect(calls).toContainEqual({ cmd: "finished_draft", args: { root: PROJECT, chat: "c1" } });
  });

  it("shows the draft once the one it picked up ends (С2б)", async () => {
    vi.useFakeTimers();
    let running = ["draft"];
    await openPanel({
      discussion: () => kept,
      creations_running: () => running,
      finished_draft: () => (running.length === 0 ? DRAFT : null),
    });
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();

    running = [];
    await nextPoll();

    expect(screen.getByRole("dialog", { name: "Черновик: docs/decision.md" })).toBeInTheDocument();
  });

  it.each(["Доработать", "Отказаться"])("has the app forget the kept draft on «%s»", async (button) => {
    const { calls } = await openPanel({ discussion: () => kept, finished_draft: () => DRAFT });

    fireEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: button }));
    await act(async () => {});

    expect(calls).toContainEqual({ cmd: "forget_draft", args: { root: PROJECT, chat: "c1" } });
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("leaves forgetting to the app when the kept draft is written", async () => {
    const { calls } = await openPanel({ discussion: () => kept, finished_draft: () => DRAFT, write_draft: () => null });

    fireEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Записать" }));
    await act(async () => {});
    await act(async () => {});

    expect(calls).toContainEqual({ cmd: "write_draft", args: { root: PROJECT, chat: "c1", draft: DRAFT } });
    expect(calls.filter((call) => call.cmd === "forget_draft")).toEqual([]);
  });
});

describe("ChatPanel project summary", () => {
  afterEach(() => {
    vi.useRealTimers();
  });

  it("shows the materials being prepared while the summary uploads them, then the wait for the answer", async () => {
    vi.useFakeTimers();
    let step: "materials" | "asking" | null = null;
    let finish: (summary: ProjectSummary) => void = () => {};
    const calls = mockCommands({
      summarize_project: () => new Promise<ProjectSummary>((resolve) => (finish = resolve)),
      discussion_step: () => step,
    });
    render(<ChatPanel chat="c1" root={PROJECT} provider="fake" />);
    await act(async () => {});

    fireEvent.click(summaryButton());
    await act(async () => {});
    expect(screen.getByText(SUMMARY_WAIT)).toBeInTheDocument();

    step = "materials";
    await act(async () => {
      vi.advanceTimersByTime(1_000);
    });
    await act(async () => {});
    expect(screen.getByText(MATERIALS_WAIT)).toBeInTheDocument();
    expect(screen.queryByText(SUMMARY_WAIT)).not.toBeInTheDocument();

    step = "asking";
    await act(async () => {
      vi.advanceTimersByTime(1_000);
    });
    await act(async () => {});
    expect(screen.getByText(SUMMARY_WAIT)).toBeInTheDocument();
    expect(screen.queryByText(MATERIALS_WAIT)).not.toBeInTheDocument();
    expect(calls).toContainEqual({ cmd: "discussion_step", args: { root: PROJECT } });

    step = null;
    await act(async () => finish({ answer: decision, warnings: [], path: null }));
    const polls = calls.filter((call) => call.cmd === "discussion_step").length;
    await act(async () => {
      vi.advanceTimersByTime(3_000);
    });
    expect(calls.filter((call) => call.cmd === "discussion_step")).toHaveLength(polls);
    expect(screen.queryByText(SUMMARY_WAIT)).not.toBeInTheDocument();
    expect(summaryMark()).toBeInTheDocument();
  });

  it("asks for the summary and shows it marked «Сводка» with its footnotes", async () => {
    let release: (summary: ProjectSummary) => void = () => {};
    const calls = mockCommands({ summarize_project: () => new Promise((resolve) => (release = resolve)) });
    const user = renderPanel();

    await user.click(summaryButton());

    expect(await screen.findByText(SUMMARY_WAIT)).toBeInTheDocument();
    expect(summaryButton()).toBeDisabled();
    expect(analyzeButton()).toBeDisabled();
    expect(askButton()).toBeDisabled();
    expect(calls).toContainEqual({ cmd: "summarize_project", args: { root: PROJECT, chat: "c1" } });

    release({ answer: decision, warnings: [], path: null });

    expect(await screen.findByText(/Ядро на Rust по выбору автора/)).toHaveTextContent("Ядро на Rust по выбору автора [1].");
    expect(summaryMark()).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Сноска 1: документация" })).toBeInTheDocument();
    expect(screen.queryByText(SUMMARY_WAIT)).not.toBeInTheDocument();
    expect(summaryButton()).toBeEnabled();
  });

  it("shows how far the notebook is behind the project beside the summary", async () => {
    const behind = "Блокнот отстаёт от проекта на 2 коммита: сводка не знает о последних изменениях — дождитесь «Знания актуальны» в шапке чата и повторите";
    mockCommands({ summarize_project: () => ({ answer: decision, warnings: [behind] }) });
    const user = renderPanel();

    await user.click(summaryButton());

    expect(await screen.findByText(behind)).toBeInTheDocument();
  });

  it("asks to sync first when the project was never synced", async () => {
    const notSynced: CommandError = {
      kind: "not_synced",
      message: "Проект ещё не синхронизирован — дождитесь «Знания актуальны» в шапке чата",
    };
    mockCommands({
      summarize_project: () => {
        throw notSynced;
      },
    });
    const user = renderPanel();

    await user.click(summaryButton());

    expect(await screen.findByRole("status")).toHaveTextContent(notSynced.message);
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("shows a summary kept in the discussion, marked, after the window is opened again", async () => {
    mockCommands({
      discussion: () => ({
        remarks: [
          { kind: "summary", text: decision.answer, citations: decision.citations, at: FIRST_AT },
          ...kept.remarks.slice(2),
        ],
      }),
    });
    renderPanel();

    expect(await screen.findByText(/Ядро на Rust по выбору автора/)).toHaveTextContent("Ядро на Rust по выбору автора [1].");
    expect(summaryMark()).toBeInTheDocument();
    expect(screen.getByText("Кто выбрал Rust?")).toBeInTheDocument();
  });

  it("leads a footnote on the report to its lines and opens the report with the quote marked", async () => {
    const calls = mockCommands({
      summarize_project: () => ({ answer: onTheReport(REPORT_LINES), warnings: [] }),
      open_report_citation: () => ({
        path: REPORT_MD,
        kind: "report",
        page: null,
        before: "### 1. Требование без реализации\n\n",
        marked: "REQ-001 не описан\nв решениях",
        after: " [1].\n",
      }),
    });
    const user = renderPanel();

    await user.click(summaryButton());

    const footnote = (await screen.findAllByRole("button", { name: REPORT_FOOTNOTE }))[0];
    expect(footnote).toHaveClass("footnote--report");
    expect(footnote).toHaveAttribute("title", `${REPORT_MD}:9-10 — открыть`);
    const label = screen.getByRole("button", { name: `[2] ${REPORT_MD}:9-10` });
    expect(within(label.closest("li")!).getByText("отчёт о несоответствиях")).toHaveClass("kind-badge--report");
    expect(screen.getByRole("button", { name: "Сноска 1: документация" })).toBeInTheDocument();

    await user.click(footnote);

    const dialog = await screen.findByRole("dialog", { name: REPORT_MD });
    expect(calls).toContainEqual({
      cmd: "open_report_citation",
      args: { root: PROJECT, path: REPORT_MD, citedText: REPORT_QUOTE },
    });
    expect(calls.some((call) => call.cmd === "open_citation")).toBe(false);
    expect(dialog.querySelector("mark")).toHaveTextContent("REQ-001 не описан в решениях");
    expect(within(dialog).getByText("отчёт о несоответствиях")).toHaveClass("kind-badge--report");
  });

  it("signs a footnote on the report the report no longer holds as without exact lines, and still opens the report", async () => {
    const calls = mockCommands({
      summarize_project: () => ({ answer: onTheReport(null), warnings: [] }),
      open_report_citation: () => ({ path: REPORT_MD, kind: "report", page: null, before: "# Отчёт\n", marked: null, after: "" }),
    });
    const user = renderPanel();

    await user.click(summaryButton());

    const footnote = (await screen.findAllByRole("button", { name: REPORT_FOOTNOTE }))[0];
    expect(footnote).toHaveAttribute("title", `${REPORT_MD} — открыть`);
    await user.click(screen.getByRole("button", { name: `[2] ${REPORT_MD} — без точных строк` }));

    const dialog = await screen.findByRole("dialog", { name: REPORT_MD });
    expect(within(dialog).getByText(/Цитата не найдена в отчёте/)).toBeInTheDocument();
    expect(calls).toContainEqual({
      cmd: "open_report_citation",
      args: { root: PROJECT, path: REPORT_MD, citedText: REPORT_QUOTE },
    });
  });

  it("shows the footnote on the report of a summary kept in the discussion after the window is opened again", async () => {
    const kept = onTheReport(REPORT_LINES);
    mockCommands({ discussion: () => ({ remarks: [{ kind: "summary", text: kept.answer, citations: kept.citations, at: FIRST_AT }] }) });
    renderPanel();

    const footnote = (await screen.findAllByRole("button", { name: REPORT_FOOTNOTE }))[0];
    expect(footnote).toHaveAttribute("title", `${REPORT_MD}:9-10 — открыть`);
  });

  it("keeps the summary off without consent and says why", () => {
    mockCommands({});
    render(<ChatPanel chat="c1" root={PROJECT} provider="notebooklm" consentMissing />);

    expect(summaryButton()).toBeDisabled();
    expect(summaryButton()).toHaveAccessibleDescription(
      "Сводка недоступна: отправка в Gemini Notebook не разрешена для этого проекта.",
    );
  });
});

const PROPOSAL: EditProposal = {
  edits: [
    {
      number: 1,
      path: "docs/specs/store.md",
      layer: "tech_docs",
      old_text: "Черновик пишет блокнот.",
      new_text: "Черновик пишет блокнот по тексту с диска.",
      rationale: "Договорились, что черновик пишется по тексту с диска",
      remark: 2,
      diff: [
        { kind: "unchanged", old_start: 3, new_start: 3, lines: ["Обсуждение хранит приложение."] },
        { kind: "removed", old_start: 4, new_start: 4, lines: ["Черновик пишет блокнот."] },
        { kind: "added", old_start: 5, new_start: 4, lines: ["Черновик пишет блокнот по тексту с диска."] },
      ],
      overlaps: [],
      state: "fit",
    },
    {
      number: 2,
      path: "docs/adr/0001-core.md",
      layer: "tech_docs",
      old_text: "Фрагмент, которого в файле уже нет.",
      new_text: "Новый текст.",
      rationale: "Договорились заменить старый фрагмент",
      remark: 4,
      diff: [
        { kind: "removed", old_start: 1, new_start: 1, lines: ["Фрагмент, которого в файле уже нет."] },
        { kind: "added", old_start: 2, new_start: 1, lines: ["Новый текст."] },
      ],
      overlaps: [],
      state: "stale",
      reason: "прежнего фрагмента нет в файле — файл изменился или модель ошиблась",
    },
    {
      number: 3,
      path: "docs/client/originals/brief.md",
      layer: null,
      old_text: "Исходный текст заказчика.",
      new_text: "Исправленный текст заказчика.",
      rationale: "Договорились поправить бриф",
      remark: 4,
      diff: [
        { kind: "removed", old_start: 1, new_start: 1, lines: ["Исходный текст заказчика."] },
        { kind: "added", old_start: 2, new_start: 1, lines: ["Исправленный текст заказчика."] },
      ],
      overlaps: [],
      state: "refused",
      reason: "оригиналы заказчика в docs/client/originals не меняются",
    },
  ],
  file_hashes: { "docs/specs/store.md": "ab12", "docs/adr/0001-core.md": "cd34" },
  warnings: ["У `docs/specs/store.md` есть PDF-двойник `docs/specs/store.pdf` — он не обновится"],
};

const EDITS_WAIT = "Модель правок ищет правки…";
const editsButton = () => screen.getByRole("button", { name: "Внести договорённости в проект" });
/** What opening the project reads, which proposing and closing the list must not add to. */
const READS = ["latest_report", "analysis_state", "discussion", "draftable_documents", "creations_running", "finished_draft"];

describe("ChatPanel edits from the discussion", () => {
  it("starts an empty chat with three chips instead of «Внести договорённости в проект»", async () => {
    mockCommands({});
    renderPanel();
    await act(async () => {});

    const chips = screen.getByRole("group", { name: "С чего начать" });
    expect(within(chips).getAllByRole("button").map((chip) => chip.textContent)).toEqual([
      "Предложить правки…",
      "Что сейчас с проектом?",
      "Где документы расходятся с кодом?",
    ]);
    expect(screen.queryByRole("button", { name: "Внести договорённости в проект" })).not.toBeInTheDocument();
    expect(screen.queryByText(/Предлагать правки не из чего/)).not.toBeInTheDocument();
  });

  it("asks the notebook a chip's question, then hides the chips and offers «Внести договорённости в проект»", async () => {
    const calls = mockCommands({ ask_in_discussion: () => decision });
    const user = renderPanel();
    await act(async () => {});

    await user.click(screen.getByRole("button", { name: "Что сейчас с проектом?" }));

    expect(await screen.findByText(/Ядро на Rust по выбору автора/)).toBeInTheDocument();
    expect(calls).toContainEqual({
      cmd: "ask_in_discussion",
      args: { root: PROJECT, chat: "c1", question: "Что сейчас с проектом?" },
    });
    expect(screen.queryByRole("group", { name: "С чего начать" })).not.toBeInTheDocument();
    expect(editsButton()).toBeEnabled();
  });

  it("proposes edits from a task typed on the chip and shows the task in the chat", async () => {
    const task = "Обнови README под новый интерфейс";
    const calls = mockCommands({ propose_task_edits: () => PROPOSAL });
    const user = renderPanel();
    await act(async () => {});

    await user.click(screen.getByRole("button", { name: "Предложить правки…" }));
    const field = screen.getByRole("textbox", { name: "Что изменить в проекте?" });
    const send = screen.getByRole("button", { name: "Предложить правки" });
    expect(field).toHaveFocus();
    expect(send).toBeDisabled();
    await user.type(field, task);
    await user.click(send);

    expect(await screen.findByRole("dialog", { name: "Предложенные правки" })).toBeInTheDocument();
    expect(calls).toContainEqual({ cmd: "propose_task_edits", args: { root: PROJECT, chat: "c1", task } });
    expect(calls.filter((call) => call.cmd === "propose_edits")).toEqual([]);
    expect(screen.getByText("Задание для правок")).toBeInTheDocument();
    expect(screen.getByText(task)).toBeInTheDocument();
    expect(screen.queryByRole("group", { name: "С чего начать" })).not.toBeInTheDocument();
  });

  it("folds the task field back on «Отмена» and on Escape without sending anything", async () => {
    const calls = mockCommands({});
    const user = renderPanel();
    await act(async () => {});

    await user.click(screen.getByRole("button", { name: "Предложить правки…" }));
    await user.click(screen.getByRole("button", { name: "Отмена" }));
    expect(screen.queryByRole("textbox", { name: "Что изменить в проекте?" })).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Предложить правки…" }));
    await user.keyboard("{Escape}");

    expect(screen.queryByRole("textbox", { name: "Что изменить в проекте?" })).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Предложить правки…" })).toHaveFocus();
    expect(calls.filter((call) => call.cmd === "propose_task_edits")).toEqual([]);
  });

  it("shows no chips while the chat's discussion is still being read", async () => {
    let release: (discussion: Discussion) => void = () => {};
    mockCommands({ discussion: () => new Promise((resolve) => (release = resolve)) });
    renderPanel();
    await act(async () => {});

    expect(screen.queryByRole("group", { name: "С чего начать" })).not.toBeInTheDocument();
    await act(async () => release(kept));
    expect(screen.queryByRole("group", { name: "С чего начать" })).not.toBeInTheDocument();
  });

  it("keeps the chips after a first question that failed", async () => {
    mockCommands({
      ask_in_discussion: () => {
        throw { kind: "not_synced", message: "Проект ещё не синхронизирован" };
      },
    });
    const user = renderPanel();
    await act(async () => {});

    await user.click(screen.getByRole("button", { name: "Что сейчас с проектом?" }));

    expect(await screen.findByText(/Проект ещё не синхронизирован/)).toBeInTheDocument();
    expect(screen.getByRole("group", { name: "С чего начать" })).toBeInTheDocument();
  });

  it("gives the typed task back when the edit model refuses it", async () => {
    mockCommands({
      propose_task_edits: () => {
        throw { kind: "busy", message: "Модель правок уже работает" };
      },
    });
    const user = renderPanel();
    await act(async () => {});

    await user.click(screen.getByRole("button", { name: "Предложить правки…" }));
    await user.type(screen.getByRole("textbox", { name: "Что изменить в проекте?" }), "Обнови README");
    await user.click(screen.getByRole("button", { name: "Предложить правки" }));

    expect(await screen.findByText("Модель правок уже работает")).toBeInTheDocument();
    expect(screen.getByRole("textbox", { name: "Что изменить в проекте?" })).toHaveValue("Обнови README");
  });

  it("drops a half-typed task and a late proposal when another chat is opened", async () => {
    let release: (proposal: EditProposal) => void = () => {};
    mockCommands({ propose_task_edits: () => new Promise((resolve) => (release = resolve)) });
    const user = userEvent.setup();
    const { rerender } = render(<ChatPanel chat="c1" root={PROJECT} provider="fake" />);
    await act(async () => {});
    await user.click(screen.getByRole("button", { name: "Предложить правки…" }));
    await user.type(screen.getByRole("textbox", { name: "Что изменить в проекте?" }), "Наполовину");
    rerender(<ChatPanel chat="c2" root={PROJECT} provider="fake" />);
    await act(async () => {});
    expect(screen.queryByRole("textbox", { name: "Что изменить в проекте?" })).not.toBeInTheDocument();

    rerender(<ChatPanel chat="c1" root={PROJECT} provider="fake" />);
    await act(async () => {});
    await user.click(screen.getByRole("button", { name: "Предложить правки…" }));
    await user.type(screen.getByRole("textbox", { name: "Что изменить в проекте?" }), "Обнови README");
    await user.click(screen.getByRole("button", { name: "Предложить правки" }));
    rerender(<ChatPanel chat="c2" root={PROJECT} provider="fake" />);
    await act(async () => release(PROPOSAL));

    expect(screen.queryByRole("dialog", { name: "Предложенные правки" })).not.toBeInTheDocument();
  });

  it("shows a kept task as the chat's first remark, with no chips", async () => {
    mockCommands({
      discussion: () => ({
        remarks: [{ kind: "task", text: "Обнови README", citations: [], at: "2026-12-10T10:00:00+02:00" }],
      }),
    });
    renderPanel();

    expect(await screen.findByText("Обнови README")).toBeInTheDocument();
    expect(screen.getByText("Задание для правок")).toBeInTheDocument();
    expect(screen.queryByRole("group", { name: "С чего начать" })).not.toBeInTheDocument();
    expect(editsButton()).toBeInTheDocument();
  });

  it("proposes edits from the kept discussion and lists each with its file, layer, diff, rationale and remark", async () => {
    let release: (proposal: EditProposal) => void = () => {};
    const calls = mockCommands({
      discussion: () => kept,
      propose_edits: () => new Promise((resolve) => (release = resolve)),
    });
    const user = renderPanel();
    await screen.findByText("Кто выбрал Rust?");

    await user.click(editsButton());

    expect(await screen.findByText(EDITS_WAIT)).toBeInTheDocument();
    expect(editsButton()).toBeDisabled();
    expect(calls).toContainEqual({ cmd: "propose_edits", args: { root: PROJECT, chat: "c1" } });

    release(PROPOSAL);

    const dialog = await screen.findByRole("dialog", { name: "Предложенные правки" });
    expect(screen.queryByText(EDITS_WAIT)).not.toBeInTheDocument();
    expect(within(dialog).getByText(PROPOSAL.warnings[0])).toBeInTheDocument();
    const [fit, stale, refused] = within(dialog).getAllByRole("listitem");
    expect(within(fit).getByText("docs/specs/store.md")).toBeInTheDocument();
    expect(within(fit).getByText("техническая документация")).toBeInTheDocument();
    expect(within(fit).getByRole("region", { name: "Удалено" })).toHaveTextContent("Черновик пишет блокнот.");
    expect(within(fit).getByRole("region", { name: "Добавлено" })).toHaveTextContent("Черновик пишет блокнот по тексту с диска.");
    expect(within(fit).getByText(/Договорились, что черновик/)).toHaveTextContent(
      "Договорились, что черновик пишется по тексту с диска · реплика 2",
    );
    expect(within(stale).getByText(/^Устарела:/)).toHaveTextContent(
      "Устарела: прежнего фрагмента нет в файле — файл изменился или модель ошиблась",
    );
    expect(within(refused).getByText(/^Отброшена:/)).toHaveTextContent(
      "Отброшена: оригиналы заказчика в docs/client/originals не меняются",
    );
    expect(within(fit).queryByText(/^(Устарела|Отброшена):/)).not.toBeInTheDocument();
  });

  it("closes the list on «Закрыть» without asking the app for anything more", async () => {
    const calls = mockCommands({ discussion: () => kept, propose_edits: () => PROPOSAL });
    const user = renderPanel();
    await screen.findByText("Кто выбрал Rust?");

    await user.click(editsButton());
    await user.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Закрыть" }));

    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(calls.filter((call) => call.cmd === "propose_edits")).toHaveLength(1);
    expect(calls.map((call) => call.cmd).filter((cmd) => cmd !== "propose_edits" && !READS.includes(cmd))).toEqual([]);
    expect(editsButton()).toBeEnabled();
  });

  it("says why under the button when proposing is refused, and lets it be tried again", async () => {
    const refusal: CommandError = {
      kind: "edit_model",
      message: "Нужен Claude Code: установите и войдите. Ставили через npm — выполните «claude install»",
    };
    mockCommands({
      discussion: () => kept,
      propose_edits: () => {
        throw refusal;
      },
    });
    const user = renderPanel();
    await screen.findByText("Кто выбрал Rust?");

    await user.click(editsButton());

    expect(await screen.findByRole("alert")).toHaveTextContent(refusal.message);
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(editsButton()).toBeEnabled();
  });

  it("keeps drafting off while edits are proposed", async () => {
    mockCommands({ discussion: () => kept, propose_edits: () => new Promise(() => {}) });
    const user = renderPanel();
    await screen.findByText("Кто выбрал Rust?");

    await user.click(editsButton());
    await screen.findByText(EDITS_WAIT);
    expect(draftButton()).toBeDisabled();
  });

  it("keeps proposing off while the draft form is open", async () => {
    mockCommands({ discussion: () => kept });
    const user = renderPanel();
    await screen.findByText("Кто выбрал Rust?");

    await user.click(draftButton());

    expect(draftPath()).toBeInTheDocument();
    expect(editsButton()).toBeDisabled();
  });

  it("shows a proposal running for another folder neither as a wait nor as a held button", async () => {
    mockCommands({ discussion: () => kept, propose_edits: () => new Promise(() => {}) });
    const user = userEvent.setup();
    const { rerender } = render(<ChatPanel chat="c1" root={PROJECT} provider="fake" />);
    await screen.findByText("Кто выбрал Rust?");
    await user.click(editsButton());
    await screen.findByText(EDITS_WAIT);

    rerender(<ChatPanel chat="c1" root={"D:\\Other"} provider="fake" />);
    await screen.findByText("Кто выбрал Rust?");

    expect(screen.queryByText(EDITS_WAIT)).not.toBeInTheDocument();
    expect(editsButton()).toBeEnabled();
  });

  it("drops the last refusal once the discussion goes on", async () => {
    mockCommands({
      discussion: () => kept,
      ask_in_discussion: () => decision,
      propose_edits: () => {
        throw { kind: "edit_model", message: "Модель правок не ответила вовремя — повторите" };
      },
    });
    const user = renderPanel();
    await screen.findByText("Кто выбрал Rust?");
    await user.click(editsButton());
    await screen.findByRole("alert");

    await ask(user, "А ещё?");

    expect(await screen.findByText("А ещё?")).toBeInTheDocument();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });
});

const SECOND_FIT: EditProposal["edits"][number] = {
  number: 4,
  path: "docs/client/F-001.md",
  layer: "client",
  old_text: "REQ-001. Документ пишется по итогам обсуждения.",
  new_text: "REQ-001. Документ пишется после подтверждения.",
  rationale: "Договорились писать документ после подтверждения",
  remark: 4,
  diff: [
    { kind: "removed", old_start: 3, new_start: 3, lines: ["REQ-001. Документ пишется по итогам обсуждения."] },
    { kind: "added", old_start: 4, new_start: 3, lines: ["REQ-001. Документ пишется после подтверждения."] },
  ],
  overlaps: [],
  state: "fit",
};
const TO_DECIDE: EditProposal = { ...PROPOSAL, edits: [...PROPOSAL.edits, SECOND_FIT] };
const ALTERNATIVE: EditProposal["edits"][number] = {
  number: 5,
  path: "docs/specs/store.md",
  layer: "tech_docs",
  old_text: "Черновик пишет блокнот.",
  new_text: "Черновик пишет ядро.",
  rationale: "Другой вариант той же договорённости",
  remark: 2,
  diff: [
    { kind: "removed", old_start: 4, new_start: 4, lines: ["Черновик пишет блокнот."] },
    { kind: "added", old_start: 5, new_start: 4, lines: ["Черновик пишет ядро."] },
  ],
  overlaps: [1],
  state: "fit",
};
const WITH_OVERLAP: EditProposal = {
  ...PROPOSAL,
  edits: [{ ...PROPOSAL.edits[0], overlaps: [5] }, ...PROPOSAL.edits.slice(1), SECOND_FIT, ALTERNATIVE],
};
const WRITTEN: EditsWritten = {
  edits: [
    { number: 1, outcome: "written" },
    { number: 2, outcome: "dropped", reason: "прежнего фрагмента нет в файле — файл изменился или модель ошиблась" },
    { number: 3, outcome: "dropped", reason: "оригиналы заказчика в docs/client/originals не меняются" },
    { number: 4, outcome: "rejected" },
  ],
  counts: { proposed: 4, written: 1, rejected: 1, dropped: 2 },
  summary: "Итог правок: предложено 4, записано 1, отклонено 1, отпало 2. Изменены файлы: `docs/specs/store.md`.",
  warnings: ["`docs/specs/store.md` изменился после прогона: записаны правки, чьи прежние фрагменты остались на месте"],
};
const writeAcceptedButton = (dialog: HTMLElement) => within(dialog).getByRole("button", { name: "Записать принятые" });
const choiceOf = (dialog: HTMLElement, number: number) =>
  within(dialog).getByRole("group", { name: `Решение по правке ${number}` });
/** An edit's decision button by its label: «Принять» / «Отклонить», «Принята» / «Отклонена» once pressed. */
const decide = (dialog: HTMLElement, number: number, name: string) => within(choiceOf(dialog, number)).getByRole("button", { name });

async function openEdits(user: ReturnType<typeof userEvent.setup>) {
  await screen.findByText("Кто выбрал Rust?");
  await user.click(editsButton());
  return screen.findByRole("dialog", { name: "Предложенные правки" });
}

describe("ChatPanel accepting and writing edits", () => {
  it("gives each fit edit a choice, undecided at first, and a stale or refused one none", async () => {
    mockCommands({ discussion: () => kept, propose_edits: () => TO_DECIDE });
    const user = renderPanel();

    const dialog = await openEdits(user);

    for (const number of [1, 4]) {
      expect(decide(dialog, number, "Принять")).toHaveAttribute("aria-pressed", "false");
      expect(decide(dialog, number, "Отклонить")).toHaveAttribute("aria-pressed", "false");
    }
    expect(within(dialog).queryByRole("group", { name: "Решение по правке 2" })).not.toBeInTheDocument();
    expect(within(dialog).queryByRole("group", { name: "Решение по правке 3" })).not.toBeInTheDocument();
  });

  it("keeps «Записать принятые» off until an edit is accepted", async () => {
    mockCommands({ discussion: () => kept, propose_edits: () => TO_DECIDE });
    const user = renderPanel();
    const dialog = await openEdits(user);

    expect(writeAcceptedButton(dialog)).toBeDisabled();
    await user.click(decide(dialog, 4, "Отклонить"));
    expect(writeAcceptedButton(dialog)).toBeDisabled();
    await user.click(decide(dialog, 1, "Принять"));
    expect(writeAcceptedButton(dialog)).toBeEnabled();
    await user.click(decide(dialog, 1, "Принята"));
    expect(writeAcceptedButton(dialog)).toBeDisabled();
  });

  it("dims an edit overlapping an accepted one, keeping its choice, and gives the choice back when that is undone", async () => {
    const calls = mockCommands({ discussion: () => kept, propose_edits: () => WITH_OVERLAP, write_edits: () => WRITTEN });
    const user = renderPanel();
    const dialog = await openEdits(user);
    const buttons = (number: number) => within(choiceOf(dialog, number)).getAllByRole("button");
    const item = (number: number) => within(dialog).getAllByRole("listitem")[number - 1];
    expect(within(dialog).queryByText(/^Пересекается с правк/)).not.toBeInTheDocument();
    await user.click(decide(dialog, 5, "Отклонить"));

    await user.click(decide(dialog, 1, "Принять"));

    for (const button of buttons(5)) expect(button).toBeDisabled();
    expect(decide(dialog, 5, "Отклонена")).toHaveAttribute("aria-pressed", "true");
    expect(within(item(5)).getByText("Пересекается с правкой 1")).toBeInTheDocument();
    for (const button of [...buttons(1), ...buttons(4)]) expect(button).toBeEnabled();

    await user.click(decide(dialog, 1, "Принята"));

    for (const button of buttons(5)) expect(button).toBeEnabled();
    expect(within(dialog).queryByText(/^Пересекается с правк/)).not.toBeInTheDocument();

    await user.click(decide(dialog, 5, "Принять"));

    for (const button of buttons(1)) expect(button).toBeDisabled();
    expect(within(item(1)).getByText("Пересекается с правкой 5")).toBeInTheDocument();
    await user.click(writeAcceptedButton(dialog));
    expect(calls).toContainEqual({
      cmd: "write_edits",
      args: { root: PROJECT, chat: "c1", proposal: WITH_OVERLAP, accepted: [5], rejected: [] },
    });
  });

  it("writes the accepted with the rejected named, then shows what became of each edit and the outcome in the feed", async () => {
    let release: (written: EditsWritten) => void = () => {};
    const written = vi.fn();
    const calls = mockCommands({
      discussion: () => kept,
      propose_edits: () => TO_DECIDE,
      write_edits: () => new Promise((resolve) => (release = resolve)),
    });
    const user = userEvent.setup();
    render(<ChatPanel chat="c1" root={PROJECT} provider="fake" onDocumentWritten={written} />);
    const dialog = await openEdits(user);
    await user.click(decide(dialog, 1, "Принять"));
    await user.click(decide(dialog, 4, "Отклонить"));

    await user.click(writeAcceptedButton(dialog));

    expect(calls).toContainEqual({
      cmd: "write_edits",
      args: { root: PROJECT, chat: "c1", proposal: TO_DECIDE, accepted: [1], rejected: [4] },
    });
    expect(within(dialog).getByRole("button", { name: "Записываю…" })).toBeDisabled();
    release(WRITTEN);

    expect(await within(dialog).findByText(WRITTEN.summary)).toBeInTheDocument();
    const [first, second, third, fourth] = within(dialog).getAllByRole("listitem");
    expect(within(first).getByText("Записана")).toBeInTheDocument();
    expect(within(second).getByText(/^Отпала:/)).toHaveTextContent(
      "Отпала: прежнего фрагмента нет в файле — файл изменился или модель ошиблась",
    );
    expect(within(third).getByText(/^Отпала:/)).toBeInTheDocument();
    expect(within(fourth).getByText("Отклонена")).toBeInTheDocument();
    expect(within(dialog).getByText(WRITTEN.warnings[0])).toBeInTheDocument();
    expect(within(dialog).queryByRole("group", { name: /^Решение по правке/ })).not.toBeInTheDocument();
    expect(within(dialog).queryByRole("button", { name: "Записать принятые" })).not.toBeInTheDocument();
    expect(written).toHaveBeenCalledTimes(1);

    await user.click(within(dialog).getByRole("button", { name: "Закрыть" }));

    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(screen.getByText(WRITTEN.summary)).toBeInTheDocument();
  });

  it("lists an edit of code under the layer «код» and shows the outcome asking to run the tests", async () => {
    const codeEdit: EditProposal["edits"][number] = {
      number: 1,
      path: "src/lib.rs",
      layer: "code",
      old_text: "pub fn core() {}",
      new_text: "pub fn core() -> u8 { 0 }",
      rationale: "Договорились, что ядро возвращает код",
      remark: 2,
      diff: [
        { kind: "removed", old_start: 1, new_start: 1, lines: ["pub fn core() {}"] },
        { kind: "added", old_start: 2, new_start: 1, lines: ["pub fn core() -> u8 { 0 }"] },
      ],
      overlaps: [],
      state: "fit",
    };
    const summary =
      "Итог правок: предложено 1, записано 1, отклонено 0, отпало 0. Изменены файлы: `src/lib.rs`. Изменён код — прогоните тесты.";
    mockCommands({
      discussion: () => kept,
      propose_edits: () => ({ edits: [codeEdit], file_hashes: { "src/lib.rs": "ef56" }, warnings: [] }),
      write_edits: () => ({
        edits: [{ number: 1, outcome: "written" }],
        counts: { proposed: 1, written: 1, rejected: 0, dropped: 0 },
        summary,
        warnings: [],
      }),
    });
    const user = renderPanel();
    const dialog = await openEdits(user);

    const [item] = within(dialog).getAllByRole("listitem");
    expect(within(item).getByText("src/lib.rs")).toBeInTheDocument();
    expect(within(item).getByText("код")).toBeInTheDocument();

    await user.click(decide(dialog, 1, "Принять"));
    await user.click(writeAcceptedButton(dialog));

    expect(await within(dialog).findByText(summary)).toBeInTheDocument();
  });

  it("marks an edit left undecided as such after the write", async () => {
    mockCommands({
      discussion: () => kept,
      propose_edits: () => TO_DECIDE,
      write_edits: () => ({ ...WRITTEN, edits: [...WRITTEN.edits.slice(0, 3), { number: 4, outcome: "undecided" }] }),
    });
    const user = renderPanel();
    const dialog = await openEdits(user);
    await user.click(decide(dialog, 1, "Принять"));

    await user.click(writeAcceptedButton(dialog));

    const items = await within(dialog).findAllByRole("listitem");
    expect(await within(items[3]).findByText("Без решения")).toBeInTheDocument();
  });

  it("closes without writing on «Закрыть», leaving no outcome in the feed", async () => {
    const calls = mockCommands({ discussion: () => kept, propose_edits: () => TO_DECIDE });
    const user = renderPanel();
    const dialog = await openEdits(user);
    await user.click(decide(dialog, 1, "Принять"));

    await user.click(within(dialog).getByRole("button", { name: "Закрыть" }));

    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(calls.map((call) => call.cmd)).not.toContain("write_edits");
    expect(screen.queryByText(/^Итог правок/)).not.toBeInTheDocument();
  });

  it("keeps the list and the choices and says why when the write is refused", async () => {
    const damaged: CommandError = {
      kind: "internal",
      message: "Ошибка обсуждения: обсуждение C:\\discussions\\fake\\ab.json повреждено: EOF while parsing",
    };
    mockCommands({
      discussion: () => kept,
      propose_edits: () => TO_DECIDE,
      write_edits: () => {
        throw damaged;
      },
    });
    const user = renderPanel();
    const dialog = await openEdits(user);
    await user.click(decide(dialog, 1, "Принять"));

    await user.click(writeAcceptedButton(dialog));

    expect(await within(dialog).findByRole("alert")).toHaveTextContent(damaged.message);
    expect(decide(dialog, 1, "Принята")).toHaveAttribute("aria-pressed", "true");
    expect(writeAcceptedButton(dialog)).toBeEnabled();
  });

  it("shows a kept outcome of edits as a line of the feed", async () => {
    const withOutcome: Discussion = {
      remarks: [...kept.remarks, { kind: "edits", text: WRITTEN.summary, citations: [], at: SECOND_AT }],
    };
    mockCommands({ discussion: () => withOutcome });
    renderPanel();

    expect(await screen.findByText(WRITTEN.summary)).toBeInTheDocument();
  });
});

const EDIT_MODEL_CONSENT_HINT =
  "Правки недоступны: отправка в Claude Code запрещена в настройках проекта.";
const SUBSCRIPTION_NOTE = "Расходует лимит подписки Claude";
const CANCELLED: CommandError = { kind: "edit_model", message: "Прогон модели правок отменён" };

describe("ChatPanel edits by Claude Code", () => {
  afterEach(() => {
    vi.useRealTimers();
  });

  it("keeps «Внести договорённости в проект» off without the edit model's consent and names where to give it", async () => {
    mockCommands({ discussion: () => kept });
    render(<ChatPanel chat="c1" root={PROJECT} provider="notebooklm" editModelConsent="missing" />);
    await screen.findByText("Кто выбрал Rust?");

    expect(editsButton()).toBeDisabled();
    expect(editsButton()).toHaveAccessibleDescription(`${SUBSCRIPTION_NOTE} ${EDIT_MODEL_CONSENT_HINT}`);
  });

  it("asks for the edit model's consent on the first press and runs it once given", async () => {
    const calls = mockCommands({ discussion: () => kept, propose_edits: () => PROPOSAL });
    const onAsk = vi.fn(async () => true);
    const user = userEvent.setup();
    render(<ChatPanel chat="c1" root={PROJECT} provider="notebooklm" editModelConsent="unasked" onAskEditModelConsent={onAsk} />);
    await screen.findByText("Кто выбрал Rust?");

    expect(editsButton()).toBeEnabled();
    expect(editsButton()).toHaveAccessibleDescription(SUBSCRIPTION_NOTE);
    await user.click(editsButton());

    expect(onAsk).toHaveBeenCalledTimes(1);
    expect(await screen.findByRole("dialog", { name: "Предложенные правки" })).toBeInTheDocument();
    expect(calls).toContainEqual({ cmd: "propose_edits", args: { root: PROJECT, chat: "c1" } });
  });

  it("proposes nothing when the edit model's consent is refused at the question", async () => {
    const calls = mockCommands({ discussion: () => kept, propose_edits: () => PROPOSAL });
    const onAsk = vi.fn(async () => false);
    const user = userEvent.setup();
    render(<ChatPanel chat="c1" root={PROJECT} provider="notebooklm" editModelConsent="unasked" onAskEditModelConsent={onAsk} />);
    await screen.findByText("Кто выбрал Rust?");

    await user.click(editsButton());
    await act(async () => {});

    expect(onAsk).toHaveBeenCalledTimes(1);
    expect(calls.filter((call) => call.cmd === "propose_edits")).toEqual([]);
    expect(screen.queryByText(EDITS_WAIT)).not.toBeInTheDocument();
  });

  it("holds «Внести договорённости в проект» without naming a refusal while the edit model's consent is unknown", async () => {
    mockCommands({ discussion: () => kept });
    render(<ChatPanel chat="c1" root={PROJECT} provider="notebooklm" editModelConsent="unknown" />);
    await screen.findByText("Кто выбрал Rust?");

    expect(editsButton()).toBeDisabled();
    expect(editsButton()).toHaveAccessibleDescription(SUBSCRIPTION_NOTE);
  });

  it("shows how the run ended when «Отменить» did not reach the app", async () => {
    let refuse: (error: CommandError) => void = () => {};
    mockCommands({
      discussion: () => kept,
      propose_edits: () => new Promise((_resolve, reject) => (refuse = reject)),
      cancel_edits: () => {
        throw { kind: "internal", message: "Внутренняя ошибка: поток остановлен" };
      },
    });
    render(<ChatPanel chat="c1" root={PROJECT} provider="notebooklm" />);
    await screen.findByText("Кто выбрал Rust?");
    fireEvent.click(editsButton());
    fireEvent.click(await screen.findByRole("button", { name: "Отменить" }));
    await act(async () => {});

    refuse({ kind: "edit_model", message: "Модель правок не ответила вовремя — повторите" });

    expect(await screen.findByRole("alert")).toHaveTextContent("Модель правок не ответила вовремя — повторите");
  });

  it("lets edits be proposed without the notebook's consent once the edit model's is there", async () => {
    mockCommands({ discussion: () => kept });
    render(<ChatPanel chat="c1" root={PROJECT} provider="notebooklm" consentMissing />);
    await screen.findByText("Кто выбрал Rust?");

    expect(editsButton()).toBeEnabled();
    expect(editsButton()).toHaveAccessibleDescription(SUBSCRIPTION_NOTE);
  });

  it("says that a run spends the Claude subscription with the real provider only", async () => {
    mockCommands({ discussion: () => kept });
    const { rerender } = render(<ChatPanel chat="c1" root={PROJECT} provider="fake" />);
    await screen.findByText("Кто выбрал Rust?");

    expect(screen.queryByText(SUBSCRIPTION_NOTE)).not.toBeInTheDocument();

    rerender(<ChatPanel chat="c1" root={PROJECT} provider="notebooklm" />);

    expect(await screen.findByText(SUBSCRIPTION_NOTE)).toBeInTheDocument();
  });

  it("shows how long the run has gone and cancels it on «Отменить» without a refusal to show", async () => {
    vi.useFakeTimers();
    let refuse: (error: CommandError) => void = () => {};
    const calls = mockCommands({
      discussion: () => kept,
      propose_edits: () => new Promise((_resolve, reject) => (refuse = reject)),
      cancel_edits: () => {
        refuse(CANCELLED);
        return null;
      },
    });
    render(<ChatPanel chat="c1" root={PROJECT} provider="notebooklm" />);
    await act(async () => {});
    await act(async () => {});

    fireEvent.click(editsButton());
    await act(async () => {});
    expect(screen.getByRole("status")).toHaveTextContent(`${EDITS_WAIT} · 0:00`);
    await act(async () => {
      vi.advanceTimersByTime(3_000);
    });
    expect(screen.getByRole("status")).toHaveTextContent(`${EDITS_WAIT} · 0:03`);

    fireEvent.click(screen.getByRole("button", { name: "Отменить" }));
    await act(async () => {});
    await act(async () => {});

    expect(calls).toContainEqual({ cmd: "cancel_edits", args: { root: PROJECT } });
    expect(screen.queryByRole("status")).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Отменить" })).not.toBeInTheDocument();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(editsButton()).toBeEnabled();
  });

  it("shows a cancel it did not ask for, as it shows a timeout", async () => {
    mockCommands({
      discussion: () => kept,
      propose_edits: () => {
        throw CANCELLED;
      },
    });
    render(<ChatPanel chat="c1" root={PROJECT} provider="notebooklm" />);
    await screen.findByText("Кто выбрал Rust?");

    fireEvent.click(editsButton());

    expect(await screen.findByRole("alert")).toHaveTextContent(CANCELLED.message);
  });
});

describe("ChatPanel summary while the project changes", () => {
  afterEach(() => {
    vi.useRealTimers();
  });

  it("keeps the summary off while a sync runs and while an analysis found after a reload runs", async () => {
    vi.useFakeTimers();
    mockCommands({ analysis_state: (): AnalysisState => ({ state: "running", step: "синхронизация", stage: "sending" }) });
    const { rerender } = render(<ChatPanel chat="c1" root={PROJECT} provider="fake" syncing />);

    expect(summaryButton()).toBeDisabled();

    rerender(<ChatPanel chat="c1" root={PROJECT} provider="fake" />);
    await act(async () => {});
    await act(async () => {});

    expect(screen.getByText("Анализ: синхронизация")).toBeInTheDocument();
    expect(summaryButton()).toBeDisabled();
  });
});

const SYNC_PATH = "crates/livingdocs-core/src/sync.rs";
const SOURCES: AnswerSource[] = [
  { number: 1, path: SYNC_PATH, package: "Код: crates", kind: "code", lines: [{ from: 10, to: 20 }], footnotes: [1, 2, 5] },
  { number: 2, path: "docs/architecture.md", package: "Обзор проекта", kind: "docs", lines: [{ from: 3, to: 4 }], footnotes: [3] },
  { number: 3, path: null, package: "Глоссарий домена", kind: null, lines: [], footnotes: [4] },
];
const SOURCED: ChatAnswer = { answer: "Синхронизация [1] описана в архитектуре [2] и глоссарии [3].", citations: [], sources: SOURCES };
const OTHER_SOURCES: AnswerSource[] = [
  { number: 1, path: "src/Shell.tsx", package: "Код: src", kind: "code", lines: [{ from: 1, to: 5 }], footnotes: [1] },
];

const sourceChips = () => screen.queryByRole("list", { name: "Источники ответа" });

describe("ChatPanel answer sources", () => {
  it("asks every chat command for the chat the panel is opened for", async () => {
    const calls = mockCommands({ ask_in_discussion: () => decision });
    const user = renderPanel();

    await ask(user, "Почему ядро на Rust?");
    await screen.findByText(/Ядро на Rust по выбору автора/);

    expect(calls).toContainEqual({ cmd: "discussion", args: { root: PROJECT, chat: "c1" } });
    expect(calls).toContainEqual({ cmd: "ask_in_discussion", args: { root: PROJECT, chat: "c1", question: "Почему ядро на Rust?" } });
  });

  it("shows a numbered chip per source under the answer: a file's chip is colored by its kind, one without a file is idle", async () => {
    mockCommands({ ask_in_discussion: () => SOURCED });
    const user = renderPanel();

    await ask(user, "Как синхронизируется проект?");

    const chips = await screen.findByRole("list", { name: "Источники ответа" });
    const code = within(chips).getByRole("button", { name: "1 sync.rs" });
    expect(code).toHaveClass("source-chip--code");
    expect(code).toHaveAttribute("title", `${SYNC_PATH}:10-20`);
    expect(within(chips).getByRole("button", { name: "2 architecture.md" })).toHaveClass("source-chip--docs");
    const unbound = within(chips).getByRole("button", { name: "3 Глоссарий домена" });
    expect(unbound).toBeDisabled();
    expect(unbound).toHaveAttribute("title", "Сноска не привязана к файлу");
    expect(unbound).not.toHaveClass("source-chip--docs", "source-chip--code", "source-chip--client");
  });

  it("names the source of a footnote outside the project «вне проекта»", async () => {
    const outside: AnswerSource = { number: 1, path: null, package: null, kind: null, lines: [], footnotes: [1] };
    mockCommands({ ask_in_discussion: () => ({ answer: "Так [1].", citations: [], sources: [outside] }) });
    const user = renderPanel();

    await ask(user, "Откуда это?");

    expect(await screen.findByRole("button", { name: "1 вне проекта" })).toBeDisabled();
  });

  it("shows no chips under an answer without footnotes", async () => {
    const onSourcesChange = vi.fn();
    mockCommands({ ask_in_discussion: () => ({ answer: "Просто ответ.", citations: [], sources: [] }) });
    const user = userEvent.setup();
    render(<ChatPanel chat="c1" root={PROJECT} provider="fake" onSourcesChange={onSourcesChange} />);

    await ask(user, "Что нового?");

    await screen.findByText("Просто ответ.");
    expect(sourceChips()).not.toBeInTheDocument();
    expect(onSourcesChange).toHaveBeenLastCalledWith([]);
  });

  it("shows a file of the tree on a click of its chip", async () => {
    const onShowFile = vi.fn();
    mockCommands({ ask_in_discussion: () => SOURCED });
    const user = userEvent.setup();
    render(<ChatPanel chat="c1" root={PROJECT} provider="fake" onShowFile={onShowFile} />);
    await ask(user, "Как синхронизируется проект?");

    await user.click(await screen.findByRole("button", { name: "1 sync.rs" }));

    expect(onShowFile).toHaveBeenCalledWith(SYNC_PATH);
  });

  describe("selected answer", () => {
    const twoAnswers: Discussion = {
      remarks: [
        { kind: "question", text: "Что в синхронизации?", citations: [], at: FIRST_AT },
        { kind: "answer", text: "Про синхронизацию [1].", citations: [], at: FIRST_AT, sources: OTHER_SOURCES },
        { kind: "question", text: "Что в архитектуре?", citations: [], at: SECOND_AT },
        { kind: "answer", text: "Про архитектуру [1].", citations: [], at: SECOND_AT, sources: SOURCES },
      ],
    };

    it("reports no sources until there is an answer, then the last answer's, read from the kept chat", async () => {
      const onSourcesChange = vi.fn();
      mockCommands({ discussion: () => twoAnswers });
      render(<ChatPanel chat="c1" root={PROJECT} provider="fake" onSourcesChange={onSourcesChange} />);

      expect(onSourcesChange).toHaveBeenCalledWith(null);
      await screen.findByText("Про архитектуру [1].");

      await vi.waitFor(() => expect(onSourcesChange).toHaveBeenLastCalledWith(SOURCES));
      expect(screen.getByRole("group", { name: "Ответ на «Что в архитектуре?»" })).toHaveAttribute("aria-current", "true");
      expect(screen.getByRole("group", { name: "Ответ на «Что в синхронизации?»" })).not.toHaveAttribute("aria-current");
    });

    it("selects another answer on a click and reports its sources", async () => {
      const onSourcesChange = vi.fn();
      mockCommands({ discussion: () => twoAnswers });
      const user = userEvent.setup();
      render(<ChatPanel chat="c1" root={PROJECT} provider="fake" onSourcesChange={onSourcesChange} />);
      await screen.findByText("Про архитектуру [1].");

      await user.click(screen.getByText("Про синхронизацию [1]."));

      expect(onSourcesChange).toHaveBeenLastCalledWith(OTHER_SOURCES);
      expect(screen.getByRole("group", { name: "Ответ на «Что в синхронизации?»" })).toHaveAttribute("aria-current", "true");
      expect(screen.getByRole("group", { name: "Ответ на «Что в архитектуре?»" })).not.toHaveAttribute("aria-current");
    });

    it("selects the answer that has just come", async () => {
      const onSourcesChange = vi.fn();
      mockCommands({ discussion: () => twoAnswers, ask_in_discussion: () => SOURCED });
      const user = userEvent.setup();
      render(<ChatPanel chat="c1" root={PROJECT} provider="fake" onSourcesChange={onSourcesChange} />);
      await screen.findByText("Про архитектуру [1].");
      await user.click(screen.getByText("Про синхронизацию [1]."));

      await ask(user, "А теперь?");

      await screen.findByText(/описана в архитектуре/);
      expect(onSourcesChange).toHaveBeenLastCalledWith(SOURCES);
    });
  });

  it("tells the window when the chat has been saved to", async () => {
    const onChatChanged = vi.fn();
    mockCommands({ ask_in_discussion: () => decision });
    const user = userEvent.setup();
    render(<ChatPanel chat="c1" root={PROJECT} provider="fake" onChatChanged={onChatChanged} />);
    expect(onChatChanged).not.toHaveBeenCalled();

    await ask(user, "Почему ядро на Rust?");

    await screen.findByText(/Ядро на Rust по выбору автора/);
    expect(onChatChanged).toHaveBeenCalledTimes(1);
  });
});

describe("ChatPanel in the feed's action row", () => {
  const SAVED_AT = "2026-12-09T10:41:00+02:00";
  const summaryFile = "docs/summaries/2026-12-09-1041.md";
  const keptSummary = (extra: Partial<Discussion["remarks"][number]> = {}): Discussion => ({
    remarks: [{ kind: "summary", text: decision.answer, citations: decision.citations, at: SAVED_AT, ...extra }],
  });

  it("holds «Оформить документ» in an empty chat and says why", async () => {
    mockCommands({});
    renderPanel();

    const button = screen.getByRole("button", { name: "Оформить документ" });
    expect(button).toBeDisabled();
    expect(button).toHaveAccessibleDescription("Оформлять не из чего: чат пуст.");
    expect(screen.queryByRole("button", { name: "Внести договорённости в проект" })).not.toBeInTheDocument();
  });

  it("offers «Оформить документ» once the chat keeps something", async () => {
    mockCommands({ discussion: () => keptSummary() });
    renderPanel();

    await screen.findByText(/Ядро на Rust по выбору автора/);

    expect(screen.getByRole("button", { name: "Оформить документ" })).toBeEnabled();
  });

  it("links a summary to the file it was saved in and opens it whole", async () => {
    const calls = mockCommands({
      discussion: () => keptSummary({ file: summaryFile }),
      open_created: () => ({ path: summaryFile, kind: "report", page: null, before: "Текст сводки целиком", marked: null, after: "" }),
    });
    const user = renderPanel();

    await user.click(await screen.findByRole("button", { name: summaryFile }));

    expect(await screen.findByRole("dialog")).toHaveTextContent("Текст сводки целиком");
    expect(calls).toContainEqual({ cmd: "open_created", args: { root: PROJECT, kind: "summary", path: summaryFile } });
  });

  it("brings the summary asked for to the middle and lights it (С5д)", async () => {
    const otherFile = "docs/summaries/2026-12-08-0900.md";
    mockCommands({
      discussion: () => ({
        remarks: [
          { kind: "summary", text: decision.answer, citations: decision.citations, at: SAVED_AT, file: summaryFile },
          { kind: "summary", text: decision.answer, citations: decision.citations, at: SAVED_AT, file: otherFile },
        ],
      }),
    });
    const scrolled: { element: Element; options: unknown }[] = [];
    const scrollIntoView = vi.fn(function (this: Element, options?: unknown) {
      scrolled.push({ element: this, options });
    });
    Object.defineProperty(Element.prototype, "scrollIntoView", { value: scrollIntoView, configurable: true });
    try {
      render(<ChatPanel chat="c1" root={PROJECT} provider="fake" highlight={{ file: summaryFile, id: 1 }} />);

      const asked = (await screen.findByRole("button", { name: summaryFile })).closest("li")!;
      const other = screen.getByRole("button", { name: otherFile }).closest("li")!;

      await vi.waitFor(() => expect(asked).toHaveClass("chat-turn--highlighted"));
      expect(other).not.toHaveClass("chat-turn--highlighted");
      expect(scrolled).toContainEqual({ element: asked, options: { block: "center" } });
    } finally {
      delete (Element.prototype as { scrollIntoView?: unknown }).scrollIntoView;
    }
  });

  it("brings the same summary back to view when asked again", async () => {
    mockCommands({ discussion: () => keptSummary({ file: summaryFile }) });
    const scrolled: Element[] = [];
    Object.defineProperty(Element.prototype, "scrollIntoView", {
      value: function (this: Element) {
        scrolled.push(this);
      },
      configurable: true,
    });
    try {
      const { rerender } = render(<ChatPanel chat="c1" root={PROJECT} provider="fake" highlight={{ file: summaryFile, id: 1 }} />);
      const asked = (await screen.findByRole("button", { name: summaryFile })).closest("li")!;
      await vi.waitFor(() => expect(scrolled.filter((element) => element === asked)).toHaveLength(1));

      rerender(<ChatPanel chat="c1" root={PROJECT} provider="fake" highlight={{ file: summaryFile, id: 2 }} />);

      await vi.waitFor(() => expect(scrolled.filter((element) => element === asked)).toHaveLength(2));
    } finally {
      delete (Element.prototype as { scrollIntoView?: unknown }).scrollIntoView;
    }
  });

  it("marks a summary whose file is gone instead of linking it", async () => {
    mockCommands({ discussion: () => keptSummary({ file: summaryFile, file_deleted: true }) });
    renderPanel();

    expect(await screen.findByText("файл удалён")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: summaryFile })).not.toBeInTheDocument();
  });

  it("links a fresh summary to the path the app saved it at and tells the window something was created", async () => {
    mockCommands({ summarize_project: () => ({ answer: decision, warnings: [], path: summaryFile }) });
    const onCreated = vi.fn();
    const user = userEvent.setup();
    render(<ChatPanel chat="c1" root={PROJECT} provider="fake" onCreated={onCreated} />);

    await user.click(summaryButton());

    expect(await screen.findByRole("button", { name: summaryFile })).toBeInTheDocument();
    expect(onCreated).toHaveBeenCalledTimes(1);
  });

  describe("handing its actions to the window", () => {
    const ANALYSIS_NO_CONSENT = "Анализ недоступен: отправка в Gemini Notebook не разрешена для этого проекта.";
    const SUMMARY_NO_CONSENT = "Сводка недоступна: отправка в Gemini Notebook не разрешена для этого проекта.";
    const DRAFT_NO_CONSENT = "Оформление недоступно: отправка в Gemini Notebook не разрешена для этого проекта.";
    const lastSet = (onActions: Mock) => onActions.mock.lastCall?.[0] as ActionSet | undefined;
    const actionOf = (onActions: Mock, kind: ActionSet["actions"][number]["kind"]) =>
      lastSet(onActions)?.actions.find((action) => action.kind === kind);

    it("draws none of them itself and tells the window «Сводка · Сверка · Документ» in the row's order", async () => {
      mockCommands({ discussion: () => keptSummary() });
      const onActions = vi.fn();
      render(<ChatPanel chat="c1" root={PROJECT} provider="fake" onActions={onActions} />);
      await screen.findByText(/Ядро на Rust по выбору автора/);

      await vi.waitFor(() => expect(lastSet(onActions)?.actions.every((action) => !action.disabled)).toBe(true));
      expect(lastSet(onActions)!.actions.map(({ kind, caption, label }) => ({ kind, caption, label }))).toEqual([
        { kind: "sum", caption: "Сводка", label: "Сводка" },
        { kind: "report", caption: "Сверка", label: "Сверка" },
        { kind: "doc", caption: "Док", label: "Документ" },
      ]);
      expect(screen.queryByRole("button", { name: "Сводка" })).not.toBeInTheDocument();
      expect(screen.queryByRole("button", { name: "Сверка" })).not.toBeInTheDocument();
      expect(screen.queryByRole("button", { name: "Найти несоответствия" })).not.toBeInTheDocument();
      expect(screen.queryByRole("button", { name: "Оформить документ" })).not.toBeInTheDocument();
      expect(screen.getByRole("button", { name: "Внести договорённости в проект" })).toBeInTheDocument();
    });

    it("says why each is held, in the words the row has always shown", async () => {
      mockCommands({});
      const onActions = vi.fn();
      render(<ChatPanel chat="c1" root={PROJECT} provider="notebooklm" consentMissing onActions={onActions} />);

      await vi.waitFor(() => expect(actionOf(onActions, "doc")?.hints).toHaveLength(2));
      expect(actionOf(onActions, "sum")).toMatchObject({ disabled: true, hints: [SUMMARY_NO_CONSENT] });
      expect(actionOf(onActions, "report")).toMatchObject({ disabled: true, hints: ["3 вопроса блокноту", ANALYSIS_NO_CONSENT] });
      expect(actionOf(onActions, "doc")).toMatchObject({
        disabled: true,
        hints: [DRAFT_NO_CONSENT, "Оформлять не из чего: чат пуст."],
      });
      expect(screen.queryByText("Оформлять не из чего: чат пуст.")).not.toBeInTheDocument();
    });

    it("runs the summary when the window asks, with no row drawn anywhere", async () => {
      const calls = mockCommands({ summarize_project: () => ({ answer: decision, warnings: [], path: null }) });
      const onActions = vi.fn();
      render(<ChatPanel chat="c1" root={PROJECT} provider="fake" onActions={onActions} />);
      await vi.waitFor(() => expect(actionOf(onActions, "sum")?.disabled).toBe(false));

      await act(async () => actionOf(onActions, "sum")!.run());

      expect(await screen.findByText(/Ядро на Rust по выбору автора/)).toBeInTheDocument();
      expect(calls.filter((call) => call.cmd === "summarize_project")).toHaveLength(1);
    });

    const polled = { timeout: 3_000 };

    it("tells the window what it is creating — the kind, each stage of the summary and when it began — then nothing (С5з)", async () => {
      let release: (summary: ProjectSummary) => void = () => {};
      let step: DiscussionStep | null = null;
      const calls = mockCommands({
        summarize_project: () => new Promise((resolve) => (release = resolve)),
        discussion_step: () => step,
      });
      const onActions = vi.fn();
      render(<ChatPanel chat="c1" root={PROJECT} provider="fake" onActions={onActions} />);
      await vi.waitFor(() => expect(actionOf(onActions, "sum")?.disabled).toBe(false));
      const before = Date.now();

      await act(async () => actionOf(onActions, "sum")!.run());

      await vi.waitFor(() => expect(lastSet(onActions)?.creating).toMatchObject({ kind: "sum", stage: "sending" }));
      const startedAt = lastSet(onActions)!.creating!.startedAt;
      expect(startedAt).toBeGreaterThanOrEqual(before);
      expect(startedAt).toBeLessThanOrEqual(Date.now());
      step = "asking";
      await vi.waitFor(() => expect(lastSet(onActions)?.creating).toMatchObject({ kind: "sum", stage: "generating" }), polled);
      step = "saving";
      await vi.waitFor(() => expect(lastSet(onActions)?.creating).toMatchObject({ kind: "sum", stage: "saving" }), polled);
      step = null;
      const polls = calls.filter((call) => call.cmd === "discussion_step").length;
      await vi.waitFor(() => expect(calls.filter((call) => call.cmd === "discussion_step").length).toBeGreaterThan(polls + 1), polled);
      expect(lastSet(onActions)?.creating).toMatchObject({ kind: "sum", stage: "saving" });
      await act(async () => release({ answer: decision, warnings: [], path: null }));
      await vi.waitFor(() => expect(lastSet(onActions)?.creating).toBeNull());
    });

    it("tells the window an analysis found running at its stage, its start unknown", async () => {
      mockCommands({
        analysis_state: (): AnalysisState => ({ state: "running", step: "точные строки", stage: "saving" }),
      });
      const onActions = vi.fn();
      render(<ChatPanel chat="c1" root={PROJECT} provider="fake" onActions={onActions} />);

      await vi.waitFor(() =>
        expect(lastSet(onActions)?.creating).toMatchObject({ kind: "report", stage: "saving", startedAt: null }),
      );
      expect(lastSet(onActions)?.creating?.stop).toBeInstanceOf(Function);
    });

    it("tells the window a document generates while it is drafted and saves while its draft is written (С5з)", async () => {
      let releaseDraft: (draft: DocumentDraft) => void = () => {};
      let releaseWrite: () => void = () => {};
      withKept({
        draft_document: () => new Promise<DocumentDraft>((resolve) => (releaseDraft = resolve)),
        discussion_step: () => ({ section: { number: 1, of: 2 } }),
        write_draft: () => new Promise<null>((resolve) => (releaseWrite = () => resolve(null))),
      });
      const onActions = vi.fn();
      const user = userEvent.setup();
      render(<ChatPanel chat="c1" root={PROJECT} provider="fake" onActions={onActions} />);
      await vi.waitFor(() => expect(actionOf(onActions, "doc")?.disabled).toBe(false));

      await act(async () => actionOf(onActions, "doc")!.run());
      await user.type(draftPath(), "docs/decision.md");
      await user.click(screen.getByRole("button", { name: "Оформить" }));

      await vi.waitFor(() => expect(lastSet(onActions)?.creating).toMatchObject({ kind: "doc", stage: "generating" }), polled);
      await act(async () => releaseDraft(DRAFT));
      const dialog = await screen.findByRole("dialog", { name: "Черновик: docs/decision.md" });
      expect(lastSet(onActions)?.creating).toBeNull();

      await user.click(within(dialog).getByRole("button", { name: "Записать" }));
      await vi.waitFor(() => expect(lastSet(onActions)?.creating).toMatchObject({ kind: "doc", stage: "saving" }));
      await act(async () => releaseWrite());
      await vi.waitFor(() => expect(lastSet(onActions)?.creating).toBeNull());
    });
  });
});

describe("ChatPanel question waiting for the login", () => {
  const LOGIN: CommandError = { kind: "login_required", message: "вход в Gemini Notebook истёк" };
  const REFUSED = "Что такое пакет?";
  const OTHER_QUESTION = "Почему ядро на Rust?";

  function askedTimes(calls: Array<{ cmd: string; args: unknown }>, question: string) {
    return calls.filter((call) => call.cmd === "ask_in_discussion" && (call.args as { question: string }).question === question)
      .length;
  }

  function refusingOnce(otherAnswer: () => ChatAnswer | Promise<ChatAnswer> = () => decision) {
    let refused = false;
    return mockAsk((question) => {
      if (question !== REFUSED) return otherAnswer();
      if (refused) return decision;
      refused = true;
      throw LOGIN;
    });
  }

  async function refuseForLogin() {
    const user = userEvent.setup();
    const view = render(<ChatPanel chat="c1" root={PROJECT} provider="fake" />);
    await ask(user, REFUSED);
    await vi.waitFor(() => expect(questionBox()).toHaveValue(REFUSED));
    const restoreLogin = () => view.rerender(<ChatPanel chat="c1" root={PROJECT} provider="fake" loginRestored={1} />);
    return { user, restoreLogin };
  }

  it("waits in the box while another question is answered, then goes once", async () => {
    let answerOther: (answer: ChatAnswer) => void = () => {};
    const calls = refusingOnce(() => new Promise((resolve) => (answerOther = resolve)));
    const { user, restoreLogin } = await refuseForLogin();
    await user.clear(questionBox());
    await ask(user, OTHER_QUESTION);
    expect(await screen.findByText("Блокнот думает…")).toBeInTheDocument();

    restoreLogin();
    await act(async () => {});

    expect(askedTimes(calls, REFUSED)).toBe(1);
    expect(questionBox()).toHaveValue(REFUSED);

    await act(async () => answerOther(decision));

    await vi.waitFor(() => expect(askedTimes(calls, REFUSED)).toBe(2));
    await vi.waitFor(() => expect(screen.queryByText("Блокнот думает…")).not.toBeInTheDocument());
    expect(askedTimes(calls, REFUSED)).toBe(2);
    expect(questionBox()).toHaveValue("");
  });

  it("goes at once after the login when the chat is free", async () => {
    const calls = refusingOnce();
    const { restoreLogin } = await refuseForLogin();

    restoreLogin();

    await vi.waitFor(() => expect(askedTimes(calls, REFUSED)).toBe(2));
    await vi.waitFor(() => expect(screen.queryByText("Блокнот думает…")).not.toBeInTheDocument());
    expect(askedTimes(calls, REFUSED)).toBe(2);
    expect(questionBox()).toHaveValue("");
  });

  it("does not go again after the login when the person already sent it from the box", async () => {
    const calls = refusingOnce();
    const { user, restoreLogin } = await refuseForLogin();
    await user.click(askButton());
    await vi.waitFor(() => expect(askedTimes(calls, REFUSED)).toBe(2));
    await vi.waitFor(() => expect(screen.queryByText("Блокнот думает…")).not.toBeInTheDocument());

    restoreLogin();
    await act(async () => {});
    await act(async () => {});

    expect(askedTimes(calls, REFUSED)).toBe(2);
  });
});
