import { FormEvent, ReactNode, useEffect, useRef, useState } from "react";

import { ChatAnswer, Citation, DocumentView, Settings, askNotebook, errorMessage, isCommandError, openCitation } from "./api";
import { DocumentModal, KIND_NAMES, Opened } from "./DocumentModal";

type Outcome =
  | { state: "answered"; answer: ChatAnswer }
  | { state: "failed"; message: string; notSynced: boolean };

type Turn = { id: number; question: string; askedOf: string } & ({ state: "pending" } | Outcome);

const PROVIDER_NAMES: Record<Settings["provider"], string> = {
  fake: "Фейковый",
  notebooklm: "Gemini Notebook",
};

/** Questions with a short label for the history and the full wording the notebook needs to compare both sides. */
const PREPARED_QUESTIONS: ReadonlyArray<{ label: string; question: string }> = [
  {
    label: "Где документация расходится с кодом?",
    question:
      "Сравни утверждения документации (README, глоссарий, ADR, тикеты, журнал) с пакетами кода «Код: …». " +
      "Для каждого расхождения процитируй и документ, и код и скажи, что из них устарело. " +
      "Если расхождений нет, так и скажи.",
  },
];

const CODE_PACKAGE_PREFIX = "Код: ";

/** "LivingDocs-007 · Фейковый": which notebook a question went to, fixed when it is asked. */
function askedOf(root: string, provider: Settings["provider"] | null): string {
  const folder = root.split(/[\\/]/).filter(Boolean).pop() ?? root;
  return provider === null ? folder : `${folder} · ${PROVIDER_NAMES[provider]}`;
}

function citationKind(citation: Citation): DocumentView["kind"] | null {
  if (citation.package === null) return null;
  return citation.package.startsWith(CODE_PACKAGE_PREFIX) ? "code" : "docs";
}

const INLINE_MARKUP = /(\*\*[^*\n]+\*\*|`[^`\n]+`|\[\d+(?:\s*[,–-]\s*\d+)*\])/;
const HEADING_MARK = /^#{1,6}\s+/gm;

/** "[1, 3-5]" → [1, 3, 4, 5] */
function footnoteNumbers(reference: string): number[] {
  return reference
    .slice(1, -1)
    .split(",")
    .flatMap((part) => {
      const [from, to] = part.split(/[–-]/).map((n) => Number(n.trim()));
      if (to === undefined || to < from) return [from];
      return Array.from({ length: to - from + 1 }, (_, i) => from + i);
    });
}

type OpenCitation = (citation: Citation) => void;

function Footnote({ citation, onOpen }: { citation: Citation; onOpen: OpenCitation }) {
  const kind = citationKind(citation);
  if (kind === null) return <span className="footnote footnote--outside">[{citation.number}]</span>;
  return (
    <button
      type="button"
      className={`footnote footnote--${kind}`}
      aria-label={`Сноска ${citation.number}: ${KIND_NAMES[kind]}`}
      title={`${citation.package} — открыть`}
      onClick={() => onOpen(citation)}
    >
      [{citation.number}]
    </button>
  );
}

/**
 * The bit of Markdown the notebook writes: **bold**, `code`, `#` headings shown as plain lines,
 * and [n] footnotes as buttons. Built from React elements only, so notebook text can never inject markup.
 */
function NotebookText({ text, citations = [], onOpen }: { text: string; citations?: Citation[]; onOpen?: OpenCitation }) {
  const parts = text.replace(HEADING_MARK, "").split(INLINE_MARKUP);
  return (
    <>
      {parts.map((part, index): ReactNode => {
        if (index % 2 === 0) return part;
        if (part.startsWith("**")) return <strong key={index}>{part.slice(2, -2)}</strong>;
        if (part.startsWith("`")) return <code key={index}>{part.slice(1, -1)}</code>;
        const cited = footnoteNumbers(part).map((number) => citations.find((c) => c.number === number));
        if (onOpen === undefined || cited.some((citation) => citation === undefined)) return part;
        return (
          <span key={index} className="footnotes">
            {cited.map((citation) => (
              <Footnote key={citation!.number} citation={citation!} onOpen={onOpen} />
            ))}
          </span>
        );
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

/** "Сверка: документация [1][3] ↔ код [2]" — only when the answer leans on both sides. */
function comparisonLine(citations: Citation[]): string | null {
  const numbers = (kind: DocumentView["kind"]) =>
    [...new Set(citations.filter((c) => citationKind(c) === kind).map((c) => c.number))]
      .sort((a, b) => a - b)
      .map((n) => `[${n}]`)
      .join("");
  const docs = numbers("docs");
  const code = numbers("code");
  if (docs === "" || code === "") return null;
  return `Сверка: ${KIND_NAMES.docs} ${docs} ↔ ${KIND_NAMES.code} ${code}`;
}

function AnswerView({ answer, onOpen }: { answer: ChatAnswer; onOpen: OpenCitation }) {
  const comparison = comparisonLine(answer.citations);
  return (
    <>
      {comparison && <p className="chat-compare">{comparison}</p>}
      <p className="chat-answer">
        <NotebookText text={answer.answer} citations={answer.citations} onOpen={onOpen} />
      </p>
      {answer.citations.length > 0 && (
        <ol className="citations">
          {answer.citations.map((citation, index) => {
            const kind = citationKind(citation);
            return (
              <li key={`${citation.number}-${index}`} className={`citation citation--${kind ?? "outside"}`}>
                {kind && <span className={`kind-badge kind-badge--${kind}`}>{KIND_NAMES[kind]}</span>}
                {kind ? (
                  <button type="button" className="citation-label citation-open" onClick={() => onOpen(citation)}>
                    {citationLabel(citation)}
                  </button>
                ) : (
                  <span className="citation-label">{citationLabel(citation)}</span>
                )}
                <blockquote>
                  <NotebookText text={citation.cited_text} />
                </blockquote>
              </li>
            );
          })}
        </ol>
      )}
    </>
  );
}

function TurnView({ turn, onOpen }: { turn: Turn; onOpen: OpenCitation }) {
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
        {turn.state === "answered" && <AnswerView answer={turn.answer} onOpen={onOpen} />}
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
  const [opened, setOpened] = useState<Opened | null>(null);
  const lastId = useRef(0);
  const lastOpen = useRef(0);
  const scroller = useRef<HTMLDivElement>(null);
  const waiting = turns.some((turn) => turn.state === "pending");
  const project = root.trim();
  const canAsk = !waiting && !blocked && project !== "";

  useEffect(() => {
    const history = scroller.current;
    if (history) history.scrollTop = history.scrollHeight;
  }, [turns]);

  function settle(id: number, outcome: Outcome) {
    setTurns((current) => current.map((turn) => (turn.id === id ? { ...turn, ...outcome } : turn)));
  }

  /** `shown` goes to the history, `asked` to the notebook. */
  async function send(shown: string, asked: string) {
    if (!canAsk) return;
    const id = ++lastId.current;
    setTurns((current) => [...current, { id, question: shown, askedOf: askedOf(project, provider), state: "pending" }]);
    try {
      settle(id, { state: "answered", answer: await askNotebook(project, asked) });
    } catch (failure) {
      settle(id, { state: "failed", message: errorMessage(failure), notSynced: isCommandError(failure, "not_synced") });
    }
  }

  async function handleSubmit(event: FormEvent) {
    event.preventDefault();
    const asked = question.trim();
    if (asked === "" || !canAsk) return;
    setQuestion("");
    await send(asked, asked);
  }

  async function openCited(citation: Citation) {
    if (citation.package === null) return;
    const id = ++lastOpen.current;
    setOpened({ state: "loading", title: citation.package, cited: citation.cited_text });
    try {
      const view = await openCitation(project, citation.package, citation.cited_text);
      if (id === lastOpen.current) setOpened({ state: "shown", view, cited: citation.cited_text });
    } catch (failure) {
      if (id === lastOpen.current) setOpened({ state: "failed", title: citation.package, message: errorMessage(failure) });
    }
  }

  function closeDocument() {
    lastOpen.current++;
    setOpened(null);
  }

  return (
    <section aria-label="Чат с блокнотом" className="chat">
      <h2>Чат с блокнотом</h2>
      <div className="chat-scroll" ref={scroller}>
        {turns.length === 0 ? (
          <p className="chat-empty">
            Спросите о проекте — блокнот знает и документацию, и код проекта, ответит со сносками на них и покажет, где
            они расходятся.
          </p>
        ) : (
          <ol className="chat-history">
            {turns.map((turn) => (
              <TurnView key={turn.id} turn={turn} onOpen={openCited} />
            ))}
          </ol>
        )}
      </div>
      <div className="chat-prepared">
        {PREPARED_QUESTIONS.map((prepared) => (
          <button
            key={prepared.label}
            type="button"
            className="chat-prepared-button"
            disabled={!canAsk}
            onClick={() => void send(prepared.label, prepared.question)}
          >
            {prepared.label}
          </button>
        ))}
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
          <button type="submit" disabled={!canAsk || question.trim() === ""}>
            Спросить
          </button>
        </div>
      </form>
      {opened && <DocumentModal opened={opened} onClose={closeDocument} />}
    </section>
  );
}
