import { FormEvent, useRef, useState } from "react";

import { ChatAnswer, Citation, CommandError, askNotebook, errorMessage } from "./api";

type Outcome =
  | { state: "answered"; answer: ChatAnswer }
  | { state: "failed"; message: string; notSynced: boolean };

type Turn = { id: number; question: string } & ({ state: "pending" } | Outcome);

function isNotSynced(error: unknown): boolean {
  return typeof error === "object" && error !== null && (error as CommandError).kind === "not_synced";
}

/** "[1] Архитектурные решения · коммит abc1234 · 2026-11-09 10:00 +02:00" */
function citationLabel(citation: Citation): string {
  if (citation.package === null) return `[${citation.number}] источник вне проекта`;
  return [
    `[${citation.number}] ${citation.package}`,
    citation.commit === null ? "коммит неизвестен" : `коммит ${citation.commit}`,
    citation.built_at,
  ]
    .filter((part) => part !== null)
    .join(" · ");
}

function AnswerView({ answer }: { answer: ChatAnswer }) {
  return (
    <>
      <p className="chat-answer">{answer.answer}</p>
      {answer.citations.length > 0 && (
        <ol className="citations">
          {answer.citations.map((citation, index) => (
            <li key={`${citation.number}-${index}`} className="citation">
              <span className="citation-label">{citationLabel(citation)}</span>
              <blockquote>{citation.cited_text}</blockquote>
            </li>
          ))}
        </ol>
      )}
    </>
  );
}

function TurnView({ turn }: { turn: Turn }) {
  return (
    <li className="chat-turn">
      <p className="chat-question">{turn.question}</p>
      {turn.state === "pending" && (
        <p role="status" className="chat-wait">
          Блокнот думает…
        </p>
      )}
      {turn.state === "answered" && <AnswerView answer={turn.answer} />}
      {turn.state === "failed" &&
        (turn.notSynced ? (
          <p role="status" className="chat-hint">
            {turn.message}
          </p>
        ) : (
          <p role="alert" className="error">
            {turn.message}
          </p>
        ))}
    </li>
  );
}

/** Questions to the project's notebook; the history lives only as long as the window. */
export function ChatPanel({ root }: { root: string }) {
  const [question, setQuestion] = useState("");
  const [turns, setTurns] = useState<Turn[]>([]);
  const lastId = useRef(0);
  const waiting = turns.some((turn) => turn.state === "pending");

  function settle(id: number, outcome: Outcome) {
    setTurns((current) => current.map((turn) => (turn.id === id ? { ...turn, ...outcome } : turn)));
  }

  async function handleSubmit(event: FormEvent) {
    event.preventDefault();
    const asked = question.trim();
    if (asked === "" || waiting) return;
    const id = ++lastId.current;
    setTurns((current) => [...current, { id, question: asked, state: "pending" }]);
    setQuestion("");
    try {
      settle(id, { state: "answered", answer: await askNotebook(root.trim(), asked) });
    } catch (failure) {
      settle(id, { state: "failed", message: errorMessage(failure), notSynced: isNotSynced(failure) });
    }
  }

  return (
    <section aria-label="Чат с блокнотом" className="chat">
      <h2>Вопрос блокноту</h2>
      {turns.length > 0 && (
        <ol className="chat-history">
          {turns.map((turn) => (
            <TurnView key={turn.id} turn={turn} />
          ))}
        </ol>
      )}
      <form className="chat-form" onSubmit={handleSubmit}>
        <label htmlFor="chat-question">Вопрос</label>
        <div className="row">
          <input
            id="chat-question"
            value={question}
            onChange={(event) => setQuestion(event.currentTarget.value)}
            placeholder="Почему ядро на Rust?"
          />
          <button type="submit" disabled={waiting || question.trim() === "" || root.trim() === ""}>
            Спросить
          </button>
        </div>
      </form>
    </section>
  );
}
