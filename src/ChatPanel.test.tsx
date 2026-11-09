import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { mockIPC } from "@tauri-apps/api/mocks";
import { describe, expect, it } from "vitest";

import type { ChatAnswer, CommandError } from "./api";
import { ChatPanel } from "./ChatPanel";

type AskHandler = (question: string) => ChatAnswer | Promise<ChatAnswer>;

function mockAsk(onAsk: AskHandler) {
  const calls: Array<{ cmd: string; args: unknown }> = [];
  mockIPC((cmd, args) => {
    calls.push({ cmd, args });
    if (cmd === "ask") return onAsk((args as { question: string }).question);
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
      commit: "abc1234",
      built_at: "2026-11-09 10:00 +02:00",
      cited_text: "Ядро на Rust, блокнот через notebooklm-py.",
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
  render(<ChatPanel root={"D:\\LivingDocs"} />);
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
    expect(calls).toContainEqual({ cmd: "ask", args: { root: "D:\\LivingDocs", question: "Почему ядро на Rust?" } });

    release(decision);

    expect(await screen.findByText("Ядро на Rust по выбору автора [1].")).toBeInTheDocument();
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

  it("asks to sync first when the project was never synced", async () => {
    mockAsk(() => {
      const error: CommandError = {
        kind: "not_synced",
        message: "Проект ещё не синхронизирован — сначала нажмите «Синхронизировать»",
      };
      throw error;
    });
    const user = renderPanel();

    await ask(user, "Почему ядро на Rust?");

    expect(await screen.findByRole("status")).toHaveTextContent(
      "Проект ещё не синхронизирован — сначала нажмите «Синхронизировать»",
    );
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("labels a citation of a source outside the project", async () => {
    mockAsk(() => ({
      answer: "Так решил автор [1].",
      citations: [{ number: 1, package: null, commit: null, built_at: null, cited_text: "Заметка пользователя." }],
    }));
    const user = renderPanel();

    await ask(user, "Почему ядро на Rust?");

    expect(await screen.findByText("[1] источник вне проекта")).toBeInTheDocument();
  });

  it("does not ask an empty question", async () => {
    const calls = mockAsk(() => decision);
    const user = renderPanel();

    expect(askButton()).toBeDisabled();
    await user.type(questionBox(), "   ");
    expect(askButton()).toBeDisabled();
    expect(calls).toEqual([]);
  });
});
