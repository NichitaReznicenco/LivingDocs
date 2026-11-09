import { FormEvent, useEffect, useRef, useState } from "react";

import { ChatAnswer, Citation, Settings, askNotebook, errorMessage, isCommandError } from "./api";

type Outcome =
  | { state: "answered"; answer: ChatAnswer }
  | { state: "failed"; message: string; notSynced: boolean };

type Turn = { id: number; question: string; askedOf: string } & ({ state: "pending" } | Outcome);

const PROVIDER_NAMES: Record<Settings["provider"], string> = {
  fake: "Фейковый",
  notebooklm: "Gemini Notebook",
};

/** "LivingDocs-007 · Фейковый": which notebook a question went to, fixed when it is asked. */
function askedOf(root: string, provider: Settings["provider"] | null): string {
  const folder = root.split(/[\\/]/).filter(Boolean).pop() ?? root;
  return provider === null ? folder : `${folder} · ${PROVIDER_NAMES[provider]}`;
}

const INLINE_MARKUP = /(\*\*[^*\n]+\*\*|`[^`\n]+`)/;
const HEADING_MARK = /^#{1,6}\s+/gm;

/**
 * The bit of Markdown the notebook writes: **bold**, `code`, and `#` headings shown as plain lines.
 * Built from React elements only, so notebook text can never inject markup.
 */
function NotebookText({ text }: { text: string }) {
  const parts = text.replace(HEADING_MARK, "").split(INLINE_MARKUP);
  return (
    <>
      {parts.map((part, index) => {
        if (index % 2 === 0) return part;
        return part.startsWith("**") ? <strong key={index}>{part.slice(2, -2)}</strong> : <code key={index}>{part.slice(1, -1)}</code>;
      })}
    </>
  );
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
      <p className="chat-answer">
        <NotebookText text={answer.answer} />
      </p>
      {answer.citations.length > 0 && (
        <ol className="citations">
          {answer.citations.map((citation, index) => (
            <li key={`${citation.number}-${index}`} className="citation">
              <span className="citation-label">{citationLabel(citation)}</span>
              <blockquote>
                <NotebookText text={citation.cited_text} />
              </blockquote>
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
      <div className="chat-mine">
        <p className="chat-asked-of">{turn.askedOf}</p>
        <p className="chat-question">{turn.question}</p>
      </div>
      <div className="chat-reply">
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
      </div>
    </li>
  );
}

/**
 * Questions to the project's notebook; the history lives only as long as the window.
 * `blocked` holds asking while the provider choice is still being saved.
 */
export function ChatPanel({
  root,
  provider,
  blocked = false,
}: {
  root: string;
  provider: Settings["provider"] | null;
  blocked?: boolean;
}) {
  const [question, setQuestion] = useState("");
  const [turns, setTurns] = useState<Turn[]>([]);
  const lastId = useRef(0);
  const scroller = useRef<HTMLDivElement>(null);
  const waiting = turns.some((turn) => turn.state === "pending");

  useEffect(() => {
    const history = scroller.current;
    if (history) history.scrollTop = history.scrollHeight;
  }, [turns]);

  function settle(id: number, outcome: Outcome) {
    setTurns((current) => current.map((turn) => (turn.id === id ? { ...turn, ...outcome } : turn)));
  }

  async function handleSubmit(event: FormEvent) {
    event.preventDefault();
    const asked = question.trim();
    if (asked === "" || waiting || blocked) return;
    const id = ++lastId.current;
    const project = root.trim();
    setTurns((current) => [...current, { id, question: asked, askedOf: askedOf(project, provider), state: "pending" }]);
    setQuestion("");
    try {
      settle(id, { state: "answered", answer: await askNotebook(project, asked) });
    } catch (failure) {
      settle(id, { state: "failed", message: errorMessage(failure), notSynced: isCommandError(failure, "not_synced") });
    }
  }

  return (
    <section aria-label="Чат с блокнотом" className="chat">
      <h2>Чат с блокнотом</h2>
      <div className="chat-scroll" ref={scroller}>
        {turns.length === 0 ? (
          <p className="chat-empty">
            Спросите о проекте — блокнот ответит только по его документации и покажет, откуда взят ответ.
          </p>
        ) : (
          <ol className="chat-history">
            {turns.map((turn) => (
              <TurnView key={turn.id} turn={turn} />
            ))}
          </ol>
        )}
      </div>
      <form className="chat-form" onSubmit={handleSubmit}>
        <label htmlFor="chat-question" className="visually-hidden">
          Вопрос
        </label>
        <div className="row">
          <input
            id="chat-question"
            value={question}
            onChange={(event) => setQuestion(event.currentTarget.value)}
            placeholder="Почему ядро на Rust?"
          />
          <button type="submit" disabled={waiting || blocked || question.trim() === "" || root.trim() === ""}>
            Спросить
          </button>
        </div>
      </form>
    </section>
  );
}
