import { act, fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { mockIPC } from "@tauri-apps/api/mocks";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { Mock } from "vitest";

import type {
  AnswerSource,
  ChatAnswer,
  CommandError,
  Decided,
  Discussion,
  DiscussionStep,
  DocumentDraft,
  DraftFailure,
  EditProposal,
  EditsWritten,
  Mismatch,
  Place,
  Verdict,
} from "./api";
import { ChatPanel } from "./ChatPanel";
import type { ActionSet } from "./feedActions";

const NO_DISCUSSION: Discussion = { remarks: [] };

type AskHandler = (question: string) => ChatAnswer | Promise<ChatAnswer>;

function mockAsk(onAsk: AskHandler) {
  const calls: Array<{ cmd: string; args: unknown }> = [];
  mockIPC((cmd, args) => {
    calls.push({ cmd, args });
    if (cmd === "ask_in_discussion") return onAsk((args as { question: string }).question);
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
  it("shows the wait, then the answer with its quotes, each telling its package, commit and build date when pointed at", async () => {
    let release: (answer: ChatAnswer) => void = () => {};
    const calls = mockAsk(() => new Promise((resolve) => (release = resolve)));
    const user = renderPanel();

    await ask(user, "Почему ядро на Rust?");

    expect(await screen.findByText("Блокнот думает…")).toBeInTheDocument();
    expect(askButton()).toBeDisabled();
    expect(calls).toContainEqual({ cmd: "ask_in_discussion", args: { root: "D:\\LivingDocs", chat: "c1", question: "Почему ядро на Rust?", attached: [] } });

    release(decision);

    expect(await screen.findByText(/Ядро на Rust по выбору автора/)).toHaveTextContent("Ядро на Rust по выбору автора [1].");
    expect(screen.getByRole("button", { name: "1 Архитектурные решения документация" })).toBeEnabled();
    expect(screen.getByRole("button", { name: "Ядро на Rust, блокнот через notebooklm-py." })).toHaveAttribute(
      "title",
      "Архитектурные решения · коммит abc1234 · 09.11.2026, 10:00",
    );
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

  it("shows an answer the chat could not keep, says why, and holds it when the chat is read again", async () => {
    let remarks: Discussion["remarks"] = [];
    mockIPC((cmd) => {
      if (cmd === "ask_in_discussion") return { ...decision, not_kept: "обсуждение D:\\data\\chat.json недоступно: нет места" };
      if (cmd === "discussion") return { remarks };
      throw new Error(`unexpected command ${cmd}`);
    });
    const onChatChanged = vi.fn();
    const user = userEvent.setup();
    const panel = (reread: number) => (
      <ChatPanel chat="c1" root={"D:\\LivingDocs"} provider="fake" reread={reread} onChatChanged={onChatChanged} />
    );
    const { rerender } = render(panel(0));

    await ask(user, "Почему ядро на Rust?");

    const warning = await screen.findByRole("alert");
    expect(warning).toHaveTextContent("Ответ не сохранён в чате");
    expect(warning).toHaveTextContent("нет места");
    expect(screen.getByText(/Ядро на Rust по выбору автора/)).toBeInTheDocument();
    expect(onChatChanged).not.toHaveBeenCalled();

    remarks = [
      { kind: "question", text: "Что такое пакет?", citations: [], at: "2026-12-29T10:00:00+02:00" },
      { kind: "answer", text: "Тематический файл.", citations: [], at: "2026-12-29T10:00:00+02:00" },
    ];
    rerender(panel(1));

    expect(await screen.findByText("Тематический файл.")).toBeInTheDocument();
    expect(screen.getByText(/Ядро на Rust по выбору автора/)).toBeInTheDocument();
    expect(screen.getByRole("alert")).toHaveTextContent("Ответ не сохранён в чате");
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

  it("names a quote from outside the project «вне проекта» and offers nothing to open", async () => {
    mockAsk(() => ({
      answer: "Так решил автор [1].",
      citations: [{ number: 1, package: null, kind: null, commit: null, built_at: null, cited_text: "Заметка пользователя.", page: null }],
    }));
    const user = renderPanel();

    await ask(user, "Почему ядро на Rust?");

    expect(await screen.findByRole("button", { name: "1 вне проекта" })).toBeDisabled();
    expect(screen.getByRole("blockquote")).toHaveTextContent("Заметка пользователя.");
    expect(screen.queryByRole("button", { name: "Заметка пользователя." })).not.toBeInTheDocument();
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

    const answer = await screen.findByText((_, element) => element?.classList.contains("chat-answer-text") ?? false);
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

/** Opening a chat asks for its remarks, a running draft and a finished one: none, unless a test says otherwise. */
const NOTHING_SAVED_OR_RUNNING: Handlers = {
  discussion: () => NO_DISCUSSION,
  draftable_documents: () => [],
  discussion_step: () => null,
  creations_running: () => [],
  finished_draft: () => null,
  draft_failure: () => null,
  chat_question: () => null,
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
    const cited = screen.getByRole("button", { name: "1 Документация заказчика документация заказчика" }).closest("li")!;
    expect(cited).toHaveClass("answer-source--client");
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

  it("names the file of a client PDF, gives the quote its page and opens that page with the quote marked", async () => {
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
    expect(screen.getByRole("button", { name: "1 2026-11-11-brief.pdf документация заказчика" })).toBeEnabled();
    expect(screen.getByRole("button", { name: "стр. 2 Отчёт о несоответствиях пишется на" })).toHaveAttribute(
      "title",
      "Документация заказчика · коммит abc1234 · 16.11.2026, 10:00",
    );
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

const PROJECT = "D:\\LivingDocs";
const OTHER = "D:\\Other";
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

  it("opens a footnote in the file its answer was led to, not in whichever holds the quote", async () => {
    const source: AnswerSource = { number: 1, path: "docs/adr/0002.md", package: "Архитектурные решения", kind: "docs", lines: [{ from: 1, to: 2 }], footnotes: [1] };
    const calls = mockCommands({
      ask_in_discussion: () => ({ ...decision, sources: [source] }),
      open_citation: () => ({ path: "docs/adr/0002.md", kind: "docs", page: null, before: "", marked: null, after: "" }),
    });
    const user = renderPanel();
    await ask(user, "Почему ядро на Rust?");

    await user.click((await screen.findAllByRole("button", { name: "Сноска 1: документация" }))[0]);

    expect(await screen.findByRole("dialog", { name: "docs/adr/0002.md" })).toBeInTheDocument();
    expect(calls).toContainEqual({
      cmd: "open_citation",
      args: { root: PROJECT, package: "Архитектурные решения", path: "docs/adr/0002.md", citedText: decision.citations[0].cited_text },
    });
  });

  it("opens a footnote of a PDF on the page its answer was led to", async () => {
    const path = "docs/client/brief.pdf";
    const source: AnswerSource = { number: 1, path, package: "Архитектурные решения", kind: "docs", lines: [{ from: 1, to: 2 }], footnotes: [1] };
    const citation = { ...decision.citations[0], page: { path, page: 2 } };
    const calls = mockCommands({
      ask_in_discussion: () => ({ ...decision, citations: [citation], sources: [source] }),
      open_citation: () => ({ path, kind: "docs", page: 2, before: "", marked: null, after: "" }),
    });
    const user = renderPanel();
    await ask(user, "Почему ядро на Rust?");

    await user.click((await screen.findAllByRole("button", { name: /^Сноска 1: / }))[0]);

    await screen.findByRole("dialog", { name: /brief\.pdf/ });
    expect(calls).toContainEqual({
      cmd: "open_citation",
      args: { root: PROJECT, package: "Архитектурные решения", path, page: 2, citedText: citation.cited_text },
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
const docWindow = () => screen.queryByRole("dialog", { name: "Документ из этого чата" });
const draftPath = () => screen.getByRole("textbox", { name: "Путь документа" });

/** Names a new document in «Док», already open, and has it drafted. */
async function nameAndDraft(user: ReturnType<typeof userEvent.setup>, path: string) {
  await user.click(screen.getByRole("radio", { name: "Создать новый" }));
  await user.clear(draftPath());
  await user.type(draftPath(), path);
  await user.click(screen.getByRole("button", { name: "Оформить" }));
}

/** Drafting needs a chat that keeps something, so these tests read one. */
const withKept = (handlers: Handlers = {}) => mockCommands({ discussion: () => kept, ...handlers });

async function enabledDraft() {
  await screen.findByText("Кто выбрал Rust?");
  return draftButton();
}

async function draftAt(user: ReturnType<typeof userEvent.setup>, path: string) {
  await user.click(await enabledDraft());
  await nameAndDraft(user, path);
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

  it("stops a draft: «Док» comes back to the choice with its path, the window is told, and starting again drafts the same (С2)", async () => {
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
    await nameAndDraft(user, "docs/decision.md");
    await user.click(await screen.findByRole("button", { name: "Остановить" }));

    expect(calls).toContainEqual({ cmd: "cancel_creation", args: { root: PROJECT, kind: "draft" } });
    await vi.waitFor(() => expect(lastSet()?.notice).toMatchObject({ kind: "doc", told: "Создание отменено" }));
    expect(lastSet()?.creating).toEqual([]);
    expect(draftPath()).toHaveValue("docs/decision.md");
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();

    await act(async () => lastSet()!.notice!.again());
    const drafts = calls.filter((call) => call.cmd === "draft_document");
    expect(drafts).toHaveLength(2);
    expect(drafts[1].args).toEqual({ root: PROJECT, chat: "c1", path: "docs/decision.md" });
    expect(lastSet()?.notice ?? null).toBeNull();
    await act(async () => lastSet()!.creating[0].stop!());
  });

  it("goes on writing with «Док» closed, tells the window of it, and opens the draft by itself (С6а)", async () => {
    let release: (draft: DocumentDraft) => void = () => {};
    const calls = withKept({ draft_document: () => new Promise((resolve) => (release = resolve)), cancel_creation: () => null });
    const onActions = vi.fn();
    const lastSet = () => onActions.mock.lastCall?.[0] as ActionSet | undefined;
    const user = userEvent.setup();
    render(<ChatPanel chat="c1" root={PROJECT} provider="fake" onActions={onActions} />);
    await screen.findByText("Кто выбрал Rust?");
    await vi.waitFor(() => expect(lastSet()?.actions.find((action) => action.kind === "doc")?.disabled).toBe(false));
    act(() => lastSet()!.actions.find((action) => action.kind === "doc")!.run());
    await nameAndDraft(user, "docs/decision.md");

    await user.keyboard("{Escape}");

    expect(docWindow()).not.toBeInTheDocument();
    expect(lastSet()?.creating[0]).toMatchObject({ kind: "doc" });
    expect(calls.map((call) => call.cmd)).not.toContain("cancel_creation");
    await act(async () => release(DRAFT));
    expect(draftDialog()).toBeInTheDocument();
  });

  it("comes back to the choice with the reason when the notebook fails with «Док» closed", async () => {
    let refuse: (error: CommandError) => void = () => {};
    withKept({ draft_document: () => new Promise((_, reject) => (refuse = reject)) });
    const user = renderPanel();
    await draftAt(user, "docs/decision.md");
    await user.click(screen.getByRole("button", { name: "Свернуть" }));

    await act(async () => refuse({ kind: "provider", message: "Блокнот недоступен" }));

    expect(within(docWindow()!).getByRole("alert")).toHaveTextContent("Блокнот недоступен");
    expect(draftPath()).toHaveValue("docs/decision.md");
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
    expect(screen.queryByRole("dialog", { name: /^Черновик/ })).not.toBeInTheDocument();
    expect(draftPath()).toHaveValue("docs/client/originals/x.md");
  });

  it("offers the project's documents to rewrite, those the chat speaks of first (С6б)", async () => {
    const source: AnswerSource = { number: 1, path: UPDATE_PATH, package: "Документация заказчика", kind: "client", lines: [], footnotes: [1] };
    const [question, answer, ...rest] = kept.remarks;
    const calls = withKept({
      discussion: () => ({ remarks: [question, { ...answer, sources: [source] }, ...rest] }),
      draftable_documents: () => ["docs/adr/0001-core.md", UPDATE_PATH],
    });
    const user = renderPanel();

    await user.click(await enabledDraft());

    const mentioned = await screen.findByRole("radiogroup", { name: "Упоминались в этом чате" });
    expect(within(mentioned).getAllByRole("radio").map((one) => one.getAttribute("aria-label"))).toEqual([UPDATE_PATH]);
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
    await user.click(await screen.findByRole("radio", { name: UPDATE_PATH }));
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

  it("keeps drafting off without consent and says why", async () => {
    withKept({});
    render(<ChatPanel chat="c1" root={PROJECT} provider="notebooklm" notebookConsent="missing" />);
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
      fireEvent.click(screen.getByRole("radio", { name: "Создать новый" }));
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

describe("ChatPanel picking up a draft it did not start (091)", () => {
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

  it("holds only what the panel's own draft holds while a picked-up draft runs: questions stay open", async () => {
    vi.useFakeTimers();
    const { lastSet } = await openPanel({ discussion: () => kept, creations_running: () => ["draft"] });

    expect(lastSet()?.creating[0]).toMatchObject({ kind: "doc" });
    fireEvent.change(screen.getByLabelText("Вопрос"), { target: { value: "Что дальше?" } });
    expect(askButton()).toBeEnabled();
    expect(lastSet()?.actions.find((action) => action.kind === "doc")?.disabled).toBe(true);
  });

  it("shows a draft running for the project as a card, holds «Документ», stops it and opens «Док» to start again (С2, С2а, С3)", async () => {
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

    expect(lastSet()?.creating[0]).toMatchObject({ kind: "doc", stage: "generating", startedAt: null });
    expect(lastSet()?.actions.find((action) => action.kind === "doc")?.disabled).toBe(true);

    await act(async () => lastSet()!.creating[0].stop!());
    expect(calls).toContainEqual({ cmd: "cancel_creation", args: { root: PROJECT, kind: "draft" } });
    expect(lastSet()?.notice).toMatchObject({ kind: "doc", told: "Создание отменено" });
    await nextPoll();
    expect(lastSet()?.creating).toEqual([]);

    await act(async () => lastSet()!.notice!.again());
    expect(docWindow()).toBeInTheDocument();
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

  const REFUSAL = "Блокнот недоступен: отказ";
  const FAILED: DraftFailure = { path: "docs/architecture.md", error: { kind: "provider", message: REFUSAL } };
  const DOCUMENTS = () => ["README.md", "docs/architecture.md"];
  const expectFailureShown = () => {
    const shown = within(docWindow()!);
    expect(shown.getByRole("alert")).toHaveTextContent(REFUSAL);
    expect(shown.getByRole("radio", { name: "docs/architecture.md" })).toBeChecked();
  };

  it("opens «Док» with the file and the reason once the draft it picked up fails (С3)", async () => {
    vi.useFakeTimers();
    let running = ["draft"];
    await openPanel({
      discussion: () => kept,
      draftable_documents: DOCUMENTS,
      creations_running: () => running,
      draft_failure: () => (running.length === 0 ? FAILED : null),
    });
    expect(docWindow()).not.toBeInTheDocument();

    running = [];
    await nextPoll();

    expectFailureShown();
  });

  it("shows a draft's failure kept from before, and has the app forget it once the window is closed (С3)", async () => {
    const { calls } = await openPanel({ discussion: () => kept, draftable_documents: DOCUMENTS, draft_failure: () => FAILED });
    expectFailureShown();
    expect(calls).toContainEqual({ cmd: "draft_failure", args: { root: PROJECT, chat: "c1" } });

    fireEvent.click(within(docWindow()!).getByRole("button", { name: "Закрыть" }));
    await act(async () => {});

    expect(docWindow()).not.toBeInTheDocument();
    expect(calls).toContainEqual({ cmd: "forget_draft", args: { root: PROJECT, chat: "c1" } });
  });

  /** The window mounts a panel anew for each chat, as its key tells. */
  const panelOf = (chat: string) => <ChatPanel key={chat} chat={chat} root={PROJECT} provider="fake" />;

  it("keeps the window for the failed draft's own chat, also when it ends after that chat is opened again (С3а)", async () => {
    vi.useFakeTimers();
    let running = ["draft"];
    mockCommands({
      discussion: () => kept,
      draftable_documents: DOCUMENTS,
      creations_running: () => running,
      draft_failure: (args) => (running.length === 0 && (args as { chat: string }).chat === "c1" ? FAILED : null),
    });
    const { rerender } = render(panelOf("c2"));
    await nextPoll();
    rerender(panelOf("c1"));
    await nextPoll();
    expect(docWindow()).not.toBeInTheDocument();

    running = [];
    await nextPoll();

    expectFailureShown();
  });

  it("does not open «Док» in another chat for a failed draft, only back in its own (С3а)", async () => {
    mockCommands({
      discussion: () => kept,
      draftable_documents: DOCUMENTS,
      draft_failure: (args) => ((args as { chat: string }).chat === "c1" ? FAILED : null),
    });
    const { rerender } = render(panelOf("c2"));
    await act(async () => {});
    await act(async () => {});
    expect(docWindow()).not.toBeInTheDocument();

    rerender(panelOf("c1"));
    await act(async () => {});
    await act(async () => {});

    expectFailureShown();
  });

  it("asks why the draft ended only once told it no longer runs", async () => {
    let answer: (kinds: string[]) => void = () => {};
    const { calls } = await openPanel({
      discussion: () => kept,
      creations_running: () => new Promise<string[]>((resolve) => (answer = resolve)),
    });
    expect(calls.map((call) => call.cmd), "a failure kept meanwhile would be missed").not.toContain("draft_failure");

    await act(async () => answer([]));
    await act(async () => {});

    expect(calls.map((call) => call.cmd)).toContain("draft_failure");
  });

  it("has the app forget the failure its own command told, once the window is closed (С3)", async () => {
    const { calls, lastSet } = await openPanel({
      discussion: () => kept,
      draftable_documents: DOCUMENTS,
      draft_document: () => {
        throw FAILED.error;
      },
    });
    await act(async () => lastSet()!.actions.find((action) => action.kind === "doc")!.run());
    await act(async () => {});
    fireEvent.click(within(docWindow()!).getByRole("radio", { name: "docs/architecture.md" }));
    fireEvent.submit(docWindow()!.querySelector("form")!);
    await act(async () => {});
    await act(async () => {});
    expectFailureShown();
    expect(calls.filter((call) => call.cmd === "forget_draft")).toEqual([]);

    fireEvent.click(within(docWindow()!).getByRole("button", { name: "Закрыть" }));
    await act(async () => {});

    expect(calls).toContainEqual({ cmd: "forget_draft", args: { root: PROJECT, chat: "c1" } });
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

describe("ChatPanel beside the project's summary and analysis (С1)", () => {
  const SUMMARY_FILE = "docs/summaries/2026-12-22-1713.md";
  const withSummary = (extra: Partial<Discussion["remarks"][number]> = {}): Discussion => ({
    remarks: [
      { kind: "summary", text: "Всё **сделано**.", citations: [], at: "2026-12-22T17:13:00+02:00", ...extra },
      ...kept.remarks,
    ],
  });

  it("shows a summary kept by an earlier version as a line with its moment, which asks for the summary's panel (С1б)", async () => {
    const calls = mockCommands({ discussion: () => withSummary({ file: SUMMARY_FILE }) });
    const onOpenSummary = vi.fn();
    const user = userEvent.setup();
    render(<ChatPanel chat="c1" root={PROJECT} provider="fake" onOpenSummary={onOpenSummary} />);

    await user.click(await screen.findByRole("button", { name: "Сводка 22.12, 17:13" }));

    expect(onOpenSummary).toHaveBeenCalledWith(SUMMARY_FILE, "2026-12-22T17:13:00+02:00");
    expect(screen.queryByText(/Всё/)).not.toBeInTheDocument();
    expect(screen.getByText("Кто выбрал Rust?")).toBeInTheDocument();
    expect(calls.map((call) => call.cmd)).not.toContain("open_created");
  });

  it.each([
    ["файл удалён", { file: SUMMARY_FILE, file_deleted: true }],
    ["файл не сохранён", {}],
  ])("keeps the words of a kept summary folded when there is no file to open: %s", async (why, extra) => {
    mockCommands({ discussion: () => withSummary(extra) });
    renderPanel();

    const line = (await screen.findByText(`Сводка 22.12, 17:13 · ${why}`)).closest("details")!;

    expect(line).not.toHaveAttribute("open");
    expect(line).toHaveTextContent("Всё сделано.");
    expect(screen.queryByRole("button", { name: /^Сводка/ })).not.toBeInTheDocument();
  });

  it("asks the app for neither the latest report nor a running analysis", async () => {
    const calls = mockCommands({ discussion: () => kept });
    renderPanel();
    await screen.findByText("Кто выбрал Rust?");

    expect(calls.map((call) => call.cmd)).not.toContain("latest_report");
    expect(calls.map((call) => call.cmd)).not.toContain("analysis_state");
    expect(screen.queryByText("Последний отчёт")).not.toBeInTheDocument();
  });

  it("holds «Оформить документ» and «Внести договорённости в проект» while the notebook makes them too", async () => {
    mockCommands({ discussion: () => kept });
    const { rerender } = render(<ChatPanel chat="c1" root={PROJECT} provider="fake" notebookBusy />);
    await screen.findByText("Кто выбрал Rust?");

    expect(draftButton()).toBeDisabled();
    expect(editsButton()).toBeDisabled();

    rerender(<ChatPanel chat="c1" root={PROJECT} provider="fake" />);
    expect(draftButton()).toBeEnabled();
    expect(editsButton()).toBeEnabled();
  });

  it("holds a question while the notebook makes the summary or the analysis, and tells when a question of its own waits", async () => {
    let release: (answer: ChatAnswer) => void = () => {};
    mockCommands({ ask_in_discussion: () => new Promise((resolve) => (release = resolve)) });
    const onAsking = vi.fn();
    const user = userEvent.setup();
    const { rerender } = render(<ChatPanel chat="c1" root={PROJECT} provider="fake" notebookBusy onAsking={onAsking} />);
    await user.type(questionBox(), "Почему ядро на Rust?");
    expect(askButton()).toBeDisabled();
    expect(askButton()).toHaveAttribute("title", "Блокнот занят: идёт сводка или сверка");

    rerender(<ChatPanel chat="c1" root={PROJECT} provider="fake" onAsking={onAsking} />);
    await user.click(askButton());
    await vi.waitFor(() => expect(onAsking).toHaveBeenLastCalledWith(true));

    await act(async () => release(decision));
    await vi.waitFor(() => expect(onAsking).toHaveBeenLastCalledWith(false));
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
const READS = ["discussion", "draftable_documents", "creations_running", "finished_draft", "draft_failure", "chat_question"];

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
      args: { root: PROJECT, chat: "c1", question: "Что сейчас с проектом?", attached: [] },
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

  it("keeps proposing off while «Док» is open", async () => {
    mockCommands({ discussion: () => kept });
    const user = renderPanel();
    await screen.findByText("Кто выбрал Rust?");

    await user.click(draftButton());

    expect(docWindow()).toBeInTheDocument();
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
    render(<ChatPanel chat="c1" root={PROJECT} provider="notebooklm" notebookConsent="missing" />);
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

const answerSources = () => screen.queryByRole("list", { name: "Источники ответа" });

describe("ChatPanel answer sources", () => {
  it("asks every chat command for the chat the panel is opened for", async () => {
    const calls = mockCommands({ ask_in_discussion: () => decision });
    const user = renderPanel();

    await ask(user, "Почему ядро на Rust?");
    await screen.findByText(/Ядро на Rust по выбору автора/);

    expect(calls).toContainEqual({ cmd: "discussion", args: { root: PROJECT, chat: "c1" } });
    expect(calls).toContainEqual({ cmd: "ask_in_discussion", args: { root: PROJECT, chat: "c1", question: "Почему ядро на Rust?", attached: [] } });
  });

  it("lists the numbered sources in the answer's own card: a file in the colour of its kind, one without a file idle", async () => {
    mockCommands({ ask_in_discussion: () => SOURCED });
    const user = renderPanel();

    await ask(user, "Как синхронизируется проект?");

    const sources = await screen.findByRole("list", { name: "Источники ответа" });
    expect(sources.closest(".chat-answer")).toHaveTextContent("Синхронизация [1] описана в архитектуре [2]");
    const code = within(sources).getByRole("button", { name: "1 sync.rs код" });
    expect(code.closest("li")).toHaveClass("answer-source--code");
    expect(code).toHaveAttribute("title", `${SYNC_PATH}:10-20`);
    expect(within(sources).getByRole("button", { name: "2 architecture.md документация" }).closest("li")).toHaveClass("answer-source--docs");
    const unbound = within(sources).getByRole("button", { name: "3 Глоссарий домена" });
    expect(unbound).toBeDisabled();
    expect(unbound).toHaveAttribute("title", "Сноска не привязана к файлу");
    expect(unbound.closest("li")).toHaveClass("answer-source--outside");
  });

  it("names a file once however many quotes the answer takes from it, and opens the quote clicked", async () => {
    const quote = (number: number, cited_text: string) => ({ ...decision.citations[0], number, package: "Код: crates", kind: "code" as const, cited_text });
    const calls = mockCommands({
      ask_in_discussion: () => ({ ...SOURCED, citations: [quote(1, "fn sync()"), quote(2, "другой файл"), quote(1, "fn later()")] }),
      open_citation: () => ({ path: SYNC_PATH, kind: "code", page: null, before: "", marked: "fn later()", after: "" }),
      file_problems: () => ({ text: "", problems: [], notes: [] }),
    });
    const user = renderPanel();
    await ask(user, "Как синхронизируется проект?");

    const sources = await screen.findByRole("list", { name: "Источники ответа" });
    expect(within(sources).getAllByRole("listitem")).toHaveLength(3);
    expect(within(sources).getAllByText("sync.rs")).toHaveLength(1);
    const first = within(sources).getAllByRole("listitem")[0];
    expect(within(first).getAllByRole("blockquote").map((cited) => cited.textContent)).toEqual(["fn sync()", "fn later()"]);
    await user.click(within(first).getByRole("button", { name: "fn later()" }));

    expect(await screen.findByRole("dialog", { name: SYNC_PATH })).toBeInTheDocument();
    expect(calls).toContainEqual({
      cmd: "open_citation",
      args: { root: PROJECT, package: "Код: crates", path: SYNC_PATH, citedText: "fn later()" },
    });
  });

  it("names the source of a footnote outside the project «вне проекта»", async () => {
    const outside: AnswerSource = { number: 1, path: null, package: null, kind: null, lines: [], footnotes: [1] };
    mockCommands({ ask_in_discussion: () => ({ answer: "Так [1].", citations: [], sources: [outside] }) });
    const user = renderPanel();

    await ask(user, "Откуда это?");

    expect(await screen.findByRole("button", { name: "1 вне проекта" })).toBeDisabled();
  });

  it("lists no sources in an answer without footnotes", async () => {
    const onSourcesChange = vi.fn();
    mockCommands({ ask_in_discussion: () => ({ answer: "Просто ответ.", citations: [], sources: [] }) });
    const user = userEvent.setup();
    render(<ChatPanel chat="c1" root={PROJECT} provider="fake" onSourcesChange={onSourcesChange} />);

    await ask(user, "Что нового?");

    await screen.findByText("Просто ответ.");
    expect(answerSources()).not.toBeInTheDocument();
    expect(onSourcesChange).toHaveBeenLastCalledWith([]);
  });

  it("opens the file over the chat at the first of its lines on a click of its name", async () => {
    const quote = (number: number, cited_text: string) => ({ ...decision.citations[0], number, package: "Код: crates", kind: "code" as const, cited_text });
    const calls = mockCommands({
      ask_in_discussion: () => ({ ...SOURCED, citations: [quote(2, "другой файл"), quote(1, "fn sync()"), quote(1, "fn later()")] }),
      open_place: () => ({ path: SYNC_PATH, kind: "code", page: null, before: "", marked: "fn sync()", after: "" }),
      file_problems: () => ({ text: "", problems: [], notes: [] }),
    });
    const user = renderPanel();
    await ask(user, "Как синхронизируется проект?");

    await user.click(await screen.findByRole("button", { name: "1 sync.rs код" }));

    expect(await screen.findByRole("dialog", { name: SYNC_PATH })).toBeInTheDocument();
    expect(calls).toContainEqual({
      cmd: "open_place",
      args: {
        root: PROJECT,
        place: { layer: "code", package: "Код: crates", path: SYNC_PATH, line_from: 10, line_to: 20, cited_text: "fn sync()", footnotes: [] },
      },
    });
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
  it("holds «Оформить документ» in an empty chat and says why", async () => {
    mockCommands({});
    renderPanel();

    const button = screen.getByRole("button", { name: "Оформить документ" });
    expect(button).toBeDisabled();
    expect(button).toHaveAccessibleDescription("Оформлять не из чего: чат пуст.");
    expect(screen.queryByRole("button", { name: "Внести договорённости в проект" })).not.toBeInTheDocument();
  });

  it("offers «Оформить документ» once the chat keeps something", async () => {
    mockCommands({ discussion: () => kept });
    renderPanel();

    await screen.findByText("Кто выбрал Rust?");

    expect(screen.getByRole("button", { name: "Оформить документ" })).toBeEnabled();
  });

  describe("handing its actions to the window", () => {
    const DRAFT_NO_CONSENT = "Оформление недоступно: отправка в Gemini Notebook не разрешена для этого проекта.";
    const lastSet = (onActions: Mock) => onActions.mock.lastCall?.[0] as ActionSet | undefined;
    const actionOf = (onActions: Mock, kind: ActionSet["actions"][number]["kind"]) =>
      lastSet(onActions)?.actions.find((action) => action.kind === kind);

    it("does not draw the document's action itself and tells the window of it", async () => {
      mockCommands({ discussion: () => kept });
      const onActions = vi.fn();
      render(<ChatPanel chat="c1" root={PROJECT} provider="fake" onActions={onActions} />);
      await screen.findByText("Кто выбрал Rust?");

      await vi.waitFor(() => expect(lastSet(onActions)?.actions.every((action) => !action.disabled)).toBe(true));
      expect(lastSet(onActions)!.actions.map(({ kind, caption, label }) => ({ kind, caption, label }))).toEqual([
        { kind: "doc", caption: "Док", label: "Документ" },
      ]);
      expect(screen.queryByRole("button", { name: "Оформить документ" })).not.toBeInTheDocument();
      expect(screen.getByRole("button", { name: "Внести договорённости в проект" })).toBeInTheDocument();
    });

    it("says why it is held, in the words the row has always shown", async () => {
      mockCommands({});
      const onActions = vi.fn();
      render(<ChatPanel chat="c1" root={PROJECT} provider="notebooklm" notebookConsent="missing" onActions={onActions} />);

      await vi.waitFor(() => expect(actionOf(onActions, "doc")?.hints).toHaveLength(2));
      expect(actionOf(onActions, "doc")).toMatchObject({
        disabled: true,
        hints: [DRAFT_NO_CONSENT, "Оформлять не из чего: чат пуст."],
      });
      expect(screen.queryByText("Оформлять не из чего: чат пуст.")).not.toBeInTheDocument();
    });

    const polled = { timeout: 3_000 };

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
      await nameAndDraft(user, "docs/decision.md");

      await vi.waitFor(() => expect(lastSet(onActions)?.creating[0]).toMatchObject({ kind: "doc", stage: "generating" }), polled);
      await act(async () => releaseDraft(DRAFT));
      const dialog = await screen.findByRole("dialog", { name: "Черновик: docs/decision.md" });
      expect(lastSet(onActions)?.creating).toEqual([]);

      await user.click(within(dialog).getByRole("button", { name: "Записать" }));
      await vi.waitFor(() => expect(lastSet(onActions)?.creating[0]).toMatchObject({ kind: "doc", stage: "saving" }));
      await act(async () => releaseWrite());
      await vi.waitFor(() => expect(lastSet(onActions)?.creating).toEqual([]));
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

describe("ChatPanel attached to a question refused for the login", () => {
  const LOGIN: CommandError = { kind: "login_required", message: "вход в Gemini Notebook истёк" };
  const attachment = { kind: "step", title: "Согласовать скидку", text: "" } as const;
  /** The card waiting for a question: the last one, with «Убрать»; one that went with a question has none. */
  const waiting = () => screen.queryByRole("button", { name: "Убрать: Согласовать скидку" });
  const attachedTo = (calls: { cmd: string; args: unknown }[]) =>
    calls.filter((call) => call.cmd === "ask_in_discussion").map((call) => (call.args as { attached: unknown }).attached);

  async function refuseForLogin() {
    let refused = false;
    const calls = mockCommands({
      ask_in_discussion: () => {
        if (refused) return decision;
        refused = true;
        throw LOGIN;
      },
    });
    const user = userEvent.setup();
    const attach = { attachment, id: 1 };
    const view = render(<ChatPanel chat="c1" root={PROJECT} provider="fake" attach={attach} />);
    await vi.waitFor(() => expect(waiting()).toBeInTheDocument());
    await ask(user, "Как поступить?");
    await vi.waitFor(() => expect(questionBox()).toHaveValue("Как поступить?"));
    expect(waiting()).toBeInTheDocument();
    const logIn = () => view.rerender(<ChatPanel chat="c1" root={PROJECT} provider="fake" attach={attach} loginRestored={1} />);
    return { calls, user, logIn };
  }

  it("goes with it and leaves the field, though another question is being typed there", async () => {
    const { calls, user, logIn } = await refuseForLogin();
    await user.clear(questionBox());
    await user.type(questionBox(), "Другой вопрос");

    logIn();

    await vi.waitFor(() => expect(attachedTo(calls)).toEqual([[attachment], [attachment]]));
    expect(waiting()).not.toBeInTheDocument();
    expect(questionBox()).toHaveValue("Другой вопрос");
  });

  it("stays off when it was taken off before the login", async () => {
    const { calls, user, logIn } = await refuseForLogin();
    await user.click(waiting()!);

    logIn();

    await vi.waitFor(() => expect(attachedTo(calls)).toEqual([[attachment], []]));
  });
});

describe("ChatPanel mismatches and decisions", () => {
  const place = (layer: Place["layer"], path: string, line: number, cited_text: string): Place => ({
    layer,
    package: layer === "code" ? "Код: src" : "Документация заказчика",
    path,
    line_from: line,
    line_to: line,
    cited_text,
    footnotes: [],
  });
  const mismatch = (text: string): Mismatch => ({
    kind: "contradiction",
    text,
    places: [place("client", "docs/client/F-002.md", 21, "скидку 10%"), place("code", "src/discount.ts", 4, "const REGULAR_DISCOUNT = 0.15;")],
    silent: ["tech_docs"],
  });
  const DISCOUNT = mismatch("Заказчик просил 10%, код даёт 15%.");
  const CLIENT_RIGHT: Verdict = { by: "layer", layer: "client" };
  const under = (...mismatches: Decided[]): Discussion => ({
    remarks: [
      { kind: "question", text: "Какая скидка?", citations: [], at: FIRST_AT },
      { kind: "answer", text: "Скидка 10%.", citations: [], at: FIRST_AT, mismatches },
    ],
  });
  const decided = (verdict: Verdict, text: string, replaced = false): Discussion["remarks"][number] => ({
    kind: "decision",
    text,
    citations: [],
    at: SECOND_AT,
    decision: { mismatch: DISCOUNT, verdict },
    ...(replaced ? { replaced } : {}),
  });
  const cards = () => screen.queryAllByRole("group", { name: "Слои говорят разное. Кто прав?" });
  const right = (card: HTMLElement, layer: string) => within(card).getByRole("radio", { name: `Верно: ${layer}` });

  it("shows a card with «≠» and «Кто прав?» under an answer on a mismatch's lines, and keeps the pick in the chat (С3, С4)", async () => {
    let discussion = under({ mismatch: DISCOUNT });
    const calls = mockCommands({
      discussion: () => discussion,
      keep_decisions: () => {
        const answered = under({ mismatch: DISCOUNT, verdict: CLIENT_RIGHT });
        discussion = { remarks: [...answered.remarks, decided(CLIENT_RIGHT, "Договорённость: 10% — верно у заказчика")] };
        return null;
      },
    });
    const onChatChanged = vi.fn();
    const user = userEvent.setup();
    render(<ChatPanel chat="c1" root={PROJECT} provider="fake" onChatChanged={onChatChanged} />);
    await vi.waitFor(() => expect(cards()).toHaveLength(1));
    const [card] = cards();
    expect(card).toHaveTextContent("≠");
    expect(card).toHaveTextContent("Заказчик просил 10%, код даёт 15%.");
    expect(within(card).getByRole("region", { name: "техническая документация" })).toHaveTextContent("Об этом ничего не сказано");

    await user.click(right(card, "документация заказчика"));

    expect(await screen.findByText("Договорённость: 10% — верно у заказчика")).toHaveClass("chat-question");
    expect(calls).toContainEqual({
      cmd: "keep_decisions",
      args: { root: PROJECT, chat: "c1", decisions: [{ mismatch: DISCOUNT, verdict: CLIENT_RIGHT }] },
    });
    expect(onChatChanged).toHaveBeenCalledTimes(1);
    for (const shown of cards()) {
      expect(right(shown, "документация заказчика")).toBeChecked();
      expect(shown).toHaveTextContent("Договорённость: верно у заказчика");
    }
    expect(calls.map((call) => call.cmd)).not.toContain("ask_in_discussion");
  });

  it("keeps the chat as it stands around a pick: the list unfolded, the answer selected, no jump to the end", async () => {
    const many = [DISCOUNT, mismatch("Второе."), mismatch("Третье.")];
    let discussion: Discussion = {
      remarks: [...under(...many.map((one) => ({ mismatch: one }))).remarks, ...kept.remarks],
    };
    mockCommands({
      discussion: () => discussion,
      keep_decisions: () => {
        discussion = { remarks: [...discussion.remarks, decided(CLIENT_RIGHT, "Договорённость: верно у заказчика")] };
        return null;
      },
    });
    const user = renderPanel();
    await vi.waitFor(() => expect(cards()).toHaveLength(2));
    await user.click(screen.getByText("Скидка 10%."));
    await user.click(screen.getByRole("button", { name: "ещё 1" }));
    const scroller = document.querySelector<HTMLElement>(".chat-scroll")!;
    Object.defineProperty(scroller, "scrollHeight", { value: 5000, configurable: true });
    scroller.scrollTop = 40;

    await user.click(right(cards()[2], "документация заказчика"));

    await screen.findByText("Договорённость: верно у заказчика", { selector: ".chat-question" });
    expect(cards()).toHaveLength(4);
    expect(scroller.scrollTop).toBe(40);
    expect(screen.getByRole("group", { name: "Ответ на «Какая скидка?»" })).toHaveAttribute("aria-current", "true");
  });

  it("keeps a pick shown while the chat is read again after it was kept", async () => {
    let reads = 0;
    mockCommands({
      discussion: () => (++reads === 1 ? under({ mismatch: DISCOUNT, verdict: CLIENT_RIGHT }) : new Promise(() => {})),
      keep_decisions: () => null,
    });
    const user = renderPanel();
    await vi.waitFor(() => expect(cards()).toHaveLength(1));

    await user.click(right(cards()[0], "код"));
    await vi.waitFor(() => expect(reads).toBe(2));

    expect(right(cards()[0], "код")).toBeChecked();
    expect(cards()[0]).toHaveTextContent("Договорённость: верно в коде");
  });

  it("says on the card why a pick could not be kept", async () => {
    mockCommands({
      discussion: () => under({ mismatch: DISCOUNT }),
      keep_decisions: () => {
        throw DAMAGED;
      },
    });
    const user = renderPanel();
    await vi.waitFor(() => expect(cards()).toHaveLength(1));

    await user.click(right(cards()[0], "код"));

    expect(await within(cards()[0]).findByRole("alert")).toHaveTextContent(DAMAGED.message);
    expect(right(cards()[0], "код")).not.toBeChecked();
  });

  it("marks a decision a later one stands in for, with no card to pick on (С3б)", async () => {
    mockCommands({
      discussion: () => ({
        remarks: [decided({ by: "layer", layer: "code" }, "Договорённость: верно в коде", true), decided({ by: "own", text: "12%" }, "Договорённость: 12%")],
      }),
    });
    renderPanel();

    const replaced = (await screen.findByText("Договорённость: верно в коде")).closest("li")!;
    expect(replaced).toHaveTextContent("заменено");
    expect(within(replaced).queryByRole("radio")).not.toBeInTheDocument();
    expect(cards()).toHaveLength(1);
    expect(screen.queryByRole("group", { name: "С чего начать" })).not.toBeInTheDocument();
  });

  it("shows two mismatches under an answer and the rest on «ещё N» (С4б)", async () => {
    mockCommands({ discussion: () => under({ mismatch: DISCOUNT }, { mismatch: mismatch("Второе.") }, { mismatch: mismatch("Третье.") }) });
    const user = renderPanel();
    await vi.waitFor(() => expect(cards()).toHaveLength(2));

    await user.click(screen.getByRole("button", { name: "ещё 1" }));

    expect(cards()).toHaveLength(3);
    expect(screen.queryByRole("button", { name: /^ещё/ })).not.toBeInTheDocument();
  });

  it("opens the file of a quoted place over the chat", async () => {
    const calls = mockCommands({
      discussion: () => under({ mismatch: DISCOUNT }),
      open_place: () => ({ path: "src/discount.ts", kind: "code", page: null, before: "", marked: "const", after: "" }),
      file_problems: () => ({ text: "", problems: [], notes: [] }),
    });
    const user = renderPanel();
    await vi.waitFor(() => expect(cards()).toHaveLength(1));

    await user.click(within(cards()[0]).getByRole("button", { name: "discount.ts" }));

    expect(await screen.findByRole("dialog", { name: "src/discount.ts" })).toBeInTheDocument();
    expect(calls).toContainEqual({ cmd: "open_place", args: { root: PROJECT, place: DISCOUNT.places[1] } });
  });

  const taken = () => screen.queryByRole("list", { name: "Прикреплено к вопросу" });

  it("puts what is discussed into the chat once, as a card waiting for a question, and takes it off on «Убрать» (С1, С1а)", async () => {
    const calls = mockCommands({ discussion: () => under({ mismatch: DISCOUNT }), ask_in_discussion: () => decision });
    const user = renderPanel();
    await vi.waitFor(() => expect(cards()).toHaveLength(1));
    const discuss = () => user.click(within(cards()[0]).getByRole("button", { name: "Обсудить" }));

    await discuss();
    await discuss();

    expect(within(taken()!).getAllByRole("listitem")).toHaveLength(1);
    expect(taken()).toHaveTextContent("Заказчик просил 10%, код даёт 15%.");
    expect(taken()).toHaveTextContent("Слои говорят разное");
    expect(taken()!.closest(".chat-scroll")).not.toBeNull();
    expect(questionBox()).toHaveFocus();
    expect(questionBox()).toHaveAttribute("placeholder", "Что спросить об этом несоответствии?");
    await user.click(within(taken()!).getByRole("button", { name: "Убрать: Заказчик просил 10%, код даёт 15%." }));
    expect(taken()).not.toBeInTheDocument();
    expect(questionBox()).toHaveAttribute("placeholder", "Вопрос о проекте");
    expect(calls.some(({ cmd }) => cmd === "ask_in_discussion")).toBe(false);
  });

  it("sends the card with the question and keeps it above it, without «Убрать» (С2)", async () => {
    const calls = mockCommands({ discussion: () => under({ mismatch: DISCOUNT }), ask_in_discussion: () => decision });
    const user = renderPanel();
    await vi.waitFor(() => expect(cards()).toHaveLength(1));
    await user.click(within(cards()[0]).getByRole("button", { name: "Обсудить" }));

    await ask(user, "Как поступить?");

    expect(calls).toContainEqual({
      cmd: "ask_in_discussion",
      args: { root: PROJECT, chat: "c1", question: "Как поступить?", attached: [{ kind: "mismatch", mismatch: DISCOUNT }] },
    });
    const asked = (await screen.findByText("Как поступить?")).closest(".chat-turn") as HTMLElement;
    expect(within(asked).getByRole("list", { name: "Прикреплено к вопросу" })).toHaveTextContent("Заказчик просил 10%, код даёт 15%.");
    expect(screen.getAllByRole("list", { name: "Прикреплено к вопросу" })).toHaveLength(1);
    expect(screen.queryByRole("button", { name: /^Убрать/ })).not.toBeInTheDocument();
  });

  it("unfolds a mismatch's card into what each layer says, the silent one too", async () => {
    const silent: Mismatch = { ...DISCOUNT, places: DISCOUNT.places.filter(({ layer }) => layer !== "client"), silent: ["client"] };
    mockCommands({});
    const user = userEvent.setup();
    render(<ChatPanel chat="c1" root={PROJECT} provider="fake" attach={{ attachment: { kind: "mismatch", mismatch: silent }, id: 1 }} />);
    const card = await screen.findByRole("list", { name: "Прикреплено к вопросу" });
    const quote = silent.places[0].cited_text;
    expect(card).not.toHaveTextContent(quote);

    await user.click(within(card).getByRole("button", { name: /подробнее/ }));

    expect(card).toHaveTextContent(quote);
    expect(card).toHaveTextContent("документация заказчикаОб этом ничего не сказано");
    await user.click(within(card).getByRole("button", { name: /свернуть/ }));
    expect(card).not.toHaveTextContent(quote);
  });

  it("tells on a mismatch's card that a quoted layer's place was not found", async () => {
    const lost: Mismatch = { ...DISCOUNT, places: DISCOUNT.places.filter(({ layer }) => layer !== "client"), silent: [], unplaced: ["client"] };
    mockCommands({});
    const user = userEvent.setup();
    render(<ChatPanel chat="c1" root={PROJECT} provider="fake" attach={{ attachment: { kind: "mismatch", mismatch: lost }, id: 1 }} />);
    const card = await screen.findByRole("list", { name: "Прикреплено к вопросу" });

    await user.click(within(card).getByRole("button", { name: /подробнее/ }));

    expect(card).toHaveTextContent("документация заказчикаМесто не найдено");
  });

  it("unfolds a mismatch's card that has only layers whose place was not found", async () => {
    const lost: Mismatch = { ...DISCOUNT, places: [], silent: ["code"], unplaced: ["client"] };
    mockCommands({});
    const user = userEvent.setup();
    render(<ChatPanel chat="c1" root={PROJECT} provider="fake" attach={{ attachment: { kind: "mismatch", mismatch: lost }, id: 1 }} />);
    const card = await screen.findByRole("list", { name: "Прикреплено к вопросу" });

    await user.click(within(card).getByRole("button", { name: /подробнее/ }));

    expect(card).toHaveTextContent("документация заказчикаМесто не найденокодОб этом ничего не сказано");
  });

  it("shows a step in an empty chat by what to do, with why behind «подробнее»", async () => {
    mockCommands({});
    const user = userEvent.setup();
    const attachment = { kind: "step", title: "Согласовать скидку", text: "Слои говорят **разное**." } as const;
    render(<ChatPanel chat="c1" root={PROJECT} provider="fake" attach={{ attachment, id: 1 }} />);

    const card = await screen.findByRole("list", { name: "Прикреплено к вопросу" });
    expect(card).toHaveTextContent("Согласовать скидкуШаг сводки");
    expect(screen.queryByText("Спросите о проекте")).not.toBeInTheDocument();
    expect(questionBox()).toHaveAttribute("placeholder", "Что спросить об этом шаге?");
    await user.click(within(card).getByRole("button", { name: /подробнее/ }));
    expect(card).toHaveTextContent("Слои говорят разное.");
  });

  it("shows a step of a summary without steps by its words, not its Markdown (С1б)", async () => {
    mockCommands({});
    const step = (text: string) => ({ attachment: { kind: "step", title: null, text } as const, id: text.length });
    const { rerender } = render(<ChatPanel chat="c1" root={PROJECT} provider="fake" attach={step("- Первым делом запустить «Сверка».")} />);
    const card = await screen.findByRole("list", { name: "Прикреплено к вопросу" });
    expect(within(card).getByText("Первым делом запустить «Сверка».")).toBeInTheDocument();
    expect(within(card).queryByRole("button", { name: /подробнее/ })).not.toBeInTheDocument();

    rerender(<ChatPanel chat="c1" root={PROJECT} provider="fake" attach={step("- Заменить <Button> на <Link>.")} />);
    expect(await within(card).findByText("Заменить <Button> на <Link>.")).toBeInTheDocument();

    rerender(<ChatPanel chat="c1" root={PROJECT} provider="fake" attach={step("- Согласовать скидку.\n- Добавить оплату картой.")} />);
    await vi.waitFor(() => expect(within(card).getAllByRole("listitem")).toHaveLength(3));
    expect(within(card).getByText("Согласовать скидку.")).toBeInTheDocument();
    expect(card).not.toHaveTextContent("Добавить оплату картой.");
    expect(within(card).getByRole("button", { name: /подробнее/ })).toBeInTheDocument();
  });

  it("shows what a kept question was asked with above it", async () => {
    mockCommands({
      discussion: () => ({
        remarks: [
          { kind: "question", text: "Как поступить?", citations: [], at: FIRST_AT, attached: [{ kind: "step", title: "Согласовать скидку", text: "Слои говорят разное." }] },
          { kind: "answer", text: "Договориться.", citations: [], at: FIRST_AT },
        ],
      }),
    });
    renderPanel();

    const asked = (await screen.findByText("Как поступить?")).closest(".chat-turn") as HTMLElement;
    expect(within(asked).getByRole("list", { name: "Прикреплено к вопросу" })).toHaveTextContent("Согласовать скидкуШаг сводки");
  });

  it("gives a refused question back with what was attached (С10)", async () => {
    const reason = "Вопрос вместе с прикреплённым слишком длинный для блокнота: 3600 знаков из 3500 — сократите вопрос или уберите прикреплённое";
    mockCommands({
      discussion: () => kept,
      ask_in_discussion: () => {
        throw { kind: "refused", message: reason } satisfies CommandError;
      },
    });
    const user = userEvent.setup();
    const attachment = { kind: "step", title: "Согласовать скидку", text: "Слои говорят разное." } as const;
    render(<ChatPanel chat="c1" root={PROJECT} provider="fake" attach={{ attachment, id: 1 }} />);
    await screen.findByText("Кто выбрал Rust?");

    await ask(user, "Как поступить?");

    expect(await screen.findByRole("alert")).toHaveTextContent(reason);
    expect(questionBox()).toHaveValue("Как поступить?");
    expect(screen.getByRole("button", { name: "Убрать: Согласовать скидку" })).toBeInTheDocument();
  });
});

/** A question the panel finds asked already: after a reload, or on coming back from another chat. */
describe("ChatPanel question it did not ask", () => {
  const ASKED_AT = "2026-12-31T10:00:00.123456789+02:00";
  const ASKED = "Где хранится заказ?";
  const STEP = { kind: "step", title: "Согласовать скидку", text: "Слои говорят разное." } as const;
  const EARLIER: Discussion = {
    remarks: [
      { kind: "question", text: "Кто выбрал Rust?", citations: [], at: "2026-12-31T09:00:00+02:00" },
      { kind: "answer", text: "Автор.", citations: [], at: "2026-12-31T09:00:00+02:00" },
    ],
  };
  const WITH_ANSWER: Discussion = {
    remarks: [
      ...EARLIER.remarks,
      { kind: "question", text: ASKED, citations: [], at: ASKED_AT },
      { kind: "answer", text: "В таблице заказов.", citations: [], at: ASKED_AT },
    ],
  };
  const waitingFor = (error: CommandError | null = null) => ({ question: ASKED, attached: [STEP], at: ASKED_AT, error });
  const PROVIDER_ERROR: CommandError = { kind: "provider", message: "Блокнот недоступен" };
  const LOGIN: CommandError = { kind: "login_required", message: "Нужен вход" };
  const LATER = { timeout: 3_000 };

  /** The app's side: what it tells of the question, and the discussion as the answer left it. */
  function appWith(first: CommandError | null = null, handlers: Handlers = {}) {
    const app = { question: waitingFor(first) as ReturnType<typeof waitingFor> | null, discussion: EARLIER };
    const calls = mockCommands({ chat_question: () => app.question, discussion: () => app.discussion, ...handlers });
    return { app, calls };
  }

  const turnsOf = (words: string) => screen.queryAllByText(words);

  it("shows it waiting, with what was attached, and holds what its own would", async () => {
    appWith();
    const onAsking = vi.fn();
    const user = userEvent.setup();
    render(<ChatPanel chat="c1" root={PROJECT} provider="fake" onAsking={onAsking} />);

    const turn = (await screen.findByText(ASKED)).closest(".chat-turn") as HTMLElement;
    expect(within(turn).getByRole("status")).toHaveTextContent("Блокнот думает…");
    expect(within(turn).getByRole("list", { name: "Прикреплено к вопросу" })).toHaveTextContent("Согласовать скидку");
    expect(screen.getByText("Кто выбрал Rust?")).toBeInTheDocument();
    await user.type(questionBox(), "Ещё вопрос");
    expect(askButton()).toBeDisabled();
    expect(screen.getByRole("button", { name: "Оформить документ" })).toBeDisabled();
    await vi.waitFor(() => expect(onAsking).toHaveBeenLastCalledWith(true));
  });

  it("shows the answer by itself, the question once, and tells the chat changed", async () => {
    const { app } = appWith();
    const onChatChanged = vi.fn();
    const onAsking = vi.fn();
    render(<ChatPanel chat="c1" root={PROJECT} provider="fake" onChatChanged={onChatChanged} onAsking={onAsking} />);
    await screen.findByText("Блокнот думает…");

    app.discussion = WITH_ANSWER;
    app.question = null;

    expect(await screen.findByText("В таблице заказов.", {}, LATER)).toBeInTheDocument();
    expect(turnsOf(ASKED)).toHaveLength(1);
    expect(screen.queryByText("Блокнот думает…")).not.toBeInTheDocument();
    expect(onChatChanged).toHaveBeenCalledWith("c1", true);
    await vi.waitFor(() => expect(onAsking).toHaveBeenLastCalledWith(false));
  });

  it("shows why it was refused, when the refusal comes while it is shown waiting", async () => {
    const { app } = appWith();
    renderPanel();
    await screen.findByText("Блокнот думает…");

    app.question = waitingFor(PROVIDER_ERROR);

    expect(await screen.findByRole("alert", {}, LATER)).toHaveTextContent("Блокнот недоступен");
    expect(turnsOf(ASKED)).toHaveLength(1);
    expect(screen.queryByText("Блокнот думает…")).not.toBeInTheDocument();
  });

  it("shows a question refused already with why, until the next one is asked", async () => {
    appWith(PROVIDER_ERROR, { ask_in_discussion: () => ({ answer: "Ответ на новый.", citations: [] }) });
    const user = renderPanel();

    expect(await screen.findByRole("alert")).toHaveTextContent("Блокнот недоступен");
    expect(turnsOf(ASKED)).toHaveLength(1);
    expect(questionBox()).toHaveValue("");
    await ask(user, "Что в меню?");

    expect(await screen.findByText("Ответ на новый.")).toBeInTheDocument();
    expect(turnsOf(ASKED)).toHaveLength(0);
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("gives a question refused as too long back to the field too, with what was attached", async () => {
    appWith({ kind: "refused", message: "Вопрос слишком длинный" });
    renderPanel();

    expect(await screen.findByRole("alert")).toHaveTextContent("Вопрос слишком длинный");
    expect(questionBox()).toHaveValue(ASKED);
    expect(screen.getByRole("button", { name: "Убрать: Согласовать скидку" })).toBeInTheDocument();
  });

  it("puts a question refused for the login in the field, and leaves it there after a login", async () => {
    const { calls } = appWith(LOGIN);
    const onLoginRequired = vi.fn();
    /* The same card attached already is no obstacle: the field still holds the question whole. */
    const attach = { attachment: STEP, id: 1 };
    const { rerender } = render(<ChatPanel chat="c1" root={PROJECT} provider="fake" onLoginRequired={onLoginRequired} attach={attach} />);

    await vi.waitFor(() => expect(questionBox()).toHaveValue(ASKED));
    expect(screen.getByRole("button", { name: "Убрать: Согласовать скидку" })).toBeInTheDocument();
    rerender(<ChatPanel chat="c1" root={PROJECT} provider="fake" onLoginRequired={onLoginRequired} loginRestored={1} />);

    await vi.waitFor(() => expect(askButton()).toBeEnabled());
    expect(calls.filter((call) => call.cmd === "ask_in_discussion")).toEqual([]);
    expect(screen.queryByText("Блокнот думает…")).not.toBeInTheDocument();
    /* The login may have been made since: only a refusal seen as it comes asks for one. */
    expect(onLoginRequired).not.toHaveBeenCalled();
  });

  it("asks for a login when the refusal for it comes while it is shown waiting", async () => {
    const { app } = appWith();
    const onLoginRequired = vi.fn();
    render(<ChatPanel chat="c1" root={PROJECT} provider="fake" onLoginRequired={onLoginRequired} />);
    await screen.findByText("Блокнот думает…");

    app.question = waitingFor(LOGIN);

    await vi.waitFor(() => expect(questionBox()).toHaveValue(ASKED), LATER);
    expect(onLoginRequired).toHaveBeenCalledOnce();
    expect(screen.queryByText("Блокнот думает…")).not.toBeInTheDocument();
  });

  const OTHER = { kind: "step", title: "Проверить доставку", text: "Нет в коде." } as const;
  const attachedCards = () => screen.getAllByRole("button", { name: /^Убрать: / }).map((card) => card.getAttribute("aria-label"));
  const turnOf = async (words: string) => (await screen.findByText(words, { selector: ".chat-question" })).closest(".chat-turn") as HTMLElement;

  /** The refused question stands in the chat with its card and why, and is not sent, a login made or not. */
  async function expectKeptInChat() {
    const turn = await turnOf(ASKED);
    expect(within(turn).getByRole("alert")).toHaveTextContent("Нужен вход");
    expect(within(turn).getByRole("list", { name: "Прикреплено к вопросу" })).toHaveTextContent("Согласовать скидку");
  }

  it("keeps a question refused for the login in the chat when something is typed already", async () => {
    let tell: () => void = () => {};
    const told = new Promise((done) => (tell = () => done(waitingFor(LOGIN))));
    const calls = mockCommands({ chat_question: () => told, discussion: () => EARLIER });
    const user = userEvent.setup();
    const { rerender } = render(<ChatPanel chat="c1" root={PROJECT} provider="fake" />);

    await user.type(questionBox(), "Что в меню?");
    tell();

    await expectKeptInChat();
    expect(questionBox()).toHaveValue("Что в меню?");
    expect(screen.queryByRole("button", { name: /^Убрать: / })).not.toBeInTheDocument();
    rerender(<ChatPanel chat="c1" root={PROJECT} provider="fake" loginRestored={1} />);
    await vi.waitFor(() => expect(askButton()).toBeEnabled());
    expect(calls.filter((call) => call.cmd === "ask_in_discussion")).toEqual([]);
  });

  it("keeps it in the chat when something else is attached already, though the field is empty", async () => {
    const { calls } = appWith(LOGIN);
    const attach = { attachment: OTHER, id: 1 };
    const { rerender } = render(<ChatPanel chat="c1" root={PROJECT} provider="fake" attach={attach} />);

    await expectKeptInChat();
    expect(questionBox()).toHaveValue("");
    expect(attachedCards()).toEqual(["Убрать: Проверить доставку"]);
    rerender(<ChatPanel chat="c1" root={PROJECT} provider="fake" attach={attach} loginRestored={1} />);
    await act(() => new Promise((done) => setTimeout(done, 50)));
    expect(calls.filter((call) => call.cmd === "ask_in_discussion")).toEqual([]);
  });

  it("keeps it in the chat when the refusal comes while something is typed, until the next question", async () => {
    const { app, calls } = appWith(null, { ask_in_discussion: () => ({ answer: "Ответ на новый.", citations: [] }) });
    const onLoginRequired = vi.fn();
    const user = userEvent.setup();
    const panel = (more: { loginRestored?: number; reread?: number }) => (
      <ChatPanel chat="c1" root={PROJECT} provider="fake" onLoginRequired={onLoginRequired} {...more} />
    );
    const { rerender } = render(panel({}));
    await screen.findByText("Блокнот думает…");
    await user.type(questionBox(), "Что в меню?");

    app.question = waitingFor(LOGIN);

    await screen.findByRole("alert", {}, LATER);
    await expectKeptInChat();
    expect(questionBox()).toHaveValue("Что в меню?");
    expect(onLoginRequired).toHaveBeenCalledOnce();

    /* Where it stands is settled: an emptied field does not take it from the chat when the chat is read again. */
    await user.clear(questionBox());
    rerender(panel({ loginRestored: 1, reread: 1 }));
    await act(() => new Promise((done) => setTimeout(done, 50)));
    await expectKeptInChat();
    expect(questionBox()).toHaveValue("");
    expect(calls.filter((call) => call.cmd === "ask_in_discussion")).toEqual([]);

    await ask(user, "Что в меню?");
    expect(await screen.findByText("Ответ на новый.")).toBeInTheDocument();
    expect(turnsOf(ASKED)).toHaveLength(0);
  });

  it("keeps it in the chat when the refusal comes while something else is attached", async () => {
    const { app, calls } = appWith();
    const panel = (attach?: { attachment: typeof OTHER; id: number }, loginRestored?: number) => (
      <ChatPanel chat="c1" root={PROJECT} provider="fake" attach={attach} loginRestored={loginRestored} />
    );
    const { rerender } = render(panel());
    await screen.findByText("Блокнот думает…");
    rerender(panel({ attachment: OTHER, id: 1 }));

    app.question = waitingFor(LOGIN);

    await screen.findByRole("alert", {}, LATER);
    await expectKeptInChat();
    expect(questionBox()).toHaveValue("");
    expect(attachedCards()).toEqual(["Убрать: Проверить доставку"]);
    rerender(panel({ attachment: OTHER, id: 1 }, 1));
    await act(() => new Promise((done) => setTimeout(done, 50)));
    expect(calls.filter((call) => call.cmd === "ask_in_discussion")).toEqual([]);
  });

  it("does not show twice a question whose answer is in the chat already", async () => {
    mockCommands({ chat_question: () => waitingFor(), discussion: () => WITH_ANSWER });
    renderPanel();

    await screen.findByText("В таблице заказов.");

    expect(turnsOf(ASKED)).toHaveLength(1);
    expect(screen.queryByText("Блокнот думает…")).not.toBeInTheDocument();
  });

  it("shows a question waiting though the same words were asked and answered before", async () => {
    mockCommands({ chat_question: () => ({ ...waitingFor(), at: "2026-12-31T11:00:00+02:00" }), discussion: () => WITH_ANSWER });
    renderPanel();

    await screen.findByText("В таблице заказов.");

    expect(turnsOf(ASKED)).toHaveLength(2);
    expect(screen.getByText("Блокнот думает…")).toBeInTheDocument();
  });

  it("does not show again its own refused question when the chat is read again", async () => {
    let asked = false;
    mockCommands({
      discussion: () => EARLIER,
      chat_question: () => (asked ? waitingFor(PROVIDER_ERROR) : null),
      ask_in_discussion: () => {
        asked = true;
        throw PROVIDER_ERROR;
      },
    });
    const user = userEvent.setup();
    const { rerender } = render(<ChatPanel chat="c1" root={PROJECT} provider="fake" />);
    await screen.findByText("Кто выбрал Rust?");
    await ask(user, ASKED);
    await screen.findByRole("alert");

    rerender(<ChatPanel chat="c1" root={PROJECT} provider="fake" reread={1} />);
    await act(() => new Promise((done) => setTimeout(done, 50)));

    expect(turnsOf(ASKED)).toHaveLength(1);
    expect(screen.getAllByRole("alert")).toHaveLength(1);
  });
});
