import { FormEvent, KeyboardEvent, ReactNode, useEffect, useMemo, useRef, useState } from "react";

import {
  AnswerSource,
  ChatAnswer,
  Citation,
  CreationStage,
  Discussion,
  PackageKind,
  Provider,
  askInDiscussion,
  cancelCreation,
  cancelEdits,
  creationsRunning,
  discussionStep,
  DiscussionStep,
  DocumentView,
  draftDocument,
  draftableDocuments,
  EditProposal,
  errorMessage,
  finishedDraft,
  forgetDraft,
  isCommandError,
  openCitation,
  proposeEdits,
  proposeTaskEdits,
  readDiscussion,
  writeDraft,
  writeEdits,
} from "./api";
import { DocumentModal, Opened } from "./DocumentModal";
import { DraftModal, ShownDraft } from "./DraftModal";
import { formatElapsed, useElapsedSeconds } from "./elapsed";
import { EditsModal } from "./EditsModal";
import { ActionSet, CANCELLED_TEXT, Creating, NO_ACTIONS, NOTICE_MS, StopNotice, discussionStage } from "./feedActions";
import { KIND_NAMES } from "./kinds";
import { dayAndTime } from "./moments";

type Outcome =
  | { state: "answered"; answer: ChatAnswer }
  | { state: "written" }
  | { state: "failed"; message: string; notSynced: boolean };

/**
 * The edit model's consent as the window knows it: `unknown` while it is read or could not be, which holds
 * «Внести договорённости в проект» without claiming a refusal; `unasked` lets the button ask for it first.
 * The fake model needs none, so it is `given`.
 */
/** Text to put into the question, unsent, as the comparison's «Обсудить в чате» asks; `id` tells a repeated request. */
export type PrefillRequest = { text: string; id: number };

export type EditModelConsent = "given" | "missing" | "unknown" | "unasked";

/** A summary an earlier version kept in the chat: its words, its moment, and its file while there is one. */
type KeptSummary = { text: string; at: string; file: string | null; fileDeleted: boolean };

/**
 * `project` is the folder it was asked of. A document turn is the mark of a document written from the discussion, its
 * path in `question`; an edits turn is the outcome of writing edits, its line in `question`; a summary turn is one an
 * earlier version kept.
 */
type Turn = {
  id: number;
  kind: "question" | "summary" | "document" | "edits" | "task";
  project: string;
  question: string;
  askedOf: string;
  summary?: KeptSummary;
} & ({ state: "pending" } | Outcome);

const PROVIDER_NAMES: Record<Provider, string> = {
  fake: "Фейковый",
  notebooklm: "Gemini Notebook",
};

const UNBOUND_SOURCE = "Сноска не привязана к файлу";
const NO_SOURCES: AnswerSource[] = [];
const STALE_KNOWLEDGE = "Знания могли устареть: последняя синхронизация проекта не удалась.";
const QUESTION_WAIT = "Блокнот думает…";
const NOTEBOOK_BUSY = "Блокнот занят: идёт сводка или сверка";
const MATERIALS_WAIT = "Готовлю материалы для блокнота…";
const DRAFT_LABEL = "Оформить документ";
const DRAFT_NO_CONSENT_ID = "draft-no-consent";
const DRAFT_EMPTY_ID = "draft-empty";
const DRAFT_SLOT_LABEL = "Документ";
const DRAFT_CAPTION = "Док";
const DRAFT_NO_CONSENT_TEXT = "Оформление недоступно: отправка в Gemini Notebook не разрешена для этого проекта.";
const DRAFT_EMPTY_TEXT = "Оформлять не из чего: чат пуст.";
const DRAFT_WAIT = "Блокнот пишет документ…";
const PLAN_WAIT = "Блокнот составляет план…";
const INTRO_WAIT = "Блокнот пишет вступление…";

/** What the window waits for at the step of a draft: the materials, the plan, the intro, then each section. */
function draftWaitAt(step: DiscussionStep | null): string {
  if (step === "materials") return MATERIALS_WAIT;
  if (step === "planning") return PLAN_WAIT;
  if (step === "intro") return INTRO_WAIT;
  if (step !== null && typeof step === "object") return `Блокнот пишет раздел ${step.section.number} из ${step.section.of}…`;
  return DRAFT_WAIT;
}

const EDITS_LABEL = "Внести договорённости в проект";
const TASK_CHIP = "Предложить правки…";
const TASK_LABEL = "Что изменить в проекте?";
const TASK_CAPTION = "Задание для правок";
/** The questions an empty chat offers to start with, asked of the notebook as typed. */
const STARTER_QUESTIONS = ["Что сейчас с проектом?", "Где документы расходятся с кодом?"];
const EDITS_WAIT = "Модель правок ищет правки…";
const EDITS_COST_ID = "edits-cost";
const EDITS_COST = "Расходует лимит подписки Claude";
const EDITS_NO_CONSENT_ID = "edits-no-consent";
const EDITS_NO_CONSENT = "Правки недоступны: отправка в Claude Code запрещена в настройках проекта.";
const STEP_POLL_MS = 1000;
/** "LivingDocs-007 · Фейковый": which notebook a question went to, fixed when it is asked. */
function askedOf(root: string, provider: Provider | null): string {
  const folder = root.split(/[\\/]/).filter(Boolean).pop() ?? root;
  return provider === null ? folder : `${folder} · ${PROVIDER_NAMES[provider]}`;
}

/** The sides of a comparison, in the order its line names them. */
const COMPARED_KINDS: readonly PackageKind[] = ["client", "docs", "code"];

const INLINE_MARKUP = /(\*\*[^*\n]+\*\*|`[^`\n]+`|\[\d+(?:\s*[,–-]\s*\d+)*\])/;
const HEADING_MARK = /^#{1,6}\s+/gm;

/**
 * "[1, 3-5]" → [1, 3, 4, 5], none past `last`: the answer is the notebook's text, so a range in it is cut to the
 * citations it really has.
 */
function footnoteNumbers(reference: string, last: number): number[] {
  return reference
    .slice(1, -1)
    .split(",")
    .flatMap((part) => {
      const [from, to] = part.split(/[–-]/).map((n) => Number(n.trim()));
      if (from > last) return [];
      if (to === undefined || to < from) return [from];
      const end = Math.min(to, last);
      return Array.from({ length: end - from + 1 }, (_, i) => from + i);
    });
}

type OpenCitation = (citation: Citation) => void;

function Footnote({ citation, onOpen }: { citation: Citation; onOpen: OpenCitation }) {
  const { kind } = citation;
  if (kind === null) return <span className="footnote footnote--outside">[{citation.number}]</span>;
  return (
    <button
      type="button"
      className={`footnote footnote--${kind}`}
      aria-label={`Сноска ${citation.number}: ${KIND_NAMES[kind]}`}
      title={`${citedSource(citation)} — открыть`}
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
  const last = Math.max(0, ...citations.map((citation) => citation.number));
  return (
    <>
      {parts.map((part, index): ReactNode => {
        if (index % 2 === 0) return part;
        if (part.startsWith("**")) return <strong key={index}>{part.slice(2, -2)}</strong>;
        if (part.startsWith("`")) return <code key={index}>{part.slice(1, -1)}</code>;
        if (onOpen === undefined) return part;
        const cited = footnoteNumbers(part, last).map((number) => citations.find((c) => c.number === number));
        if (cited.length === 0 || cited.some((citation) => citation === undefined)) return part;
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

/** The package a citation comes from, or "2026-11-11-brief.pdf, стр. 2" for a page of a client PDF. */
function citedSource(citation: Citation): string | null {
  if (citation.page === null) return citation.package;
  const fileName = citation.page.path.slice(citation.page.path.lastIndexOf("/") + 1);
  return `${fileName}, стр. ${citation.page.page}`;
}

/** "[1] Архитектурные решения · коммит abc1234 · 2026-11-09 10:00 +02:00" */
function citationLabel(citation: Citation): string {
  if (citation.package === null) return `[${citation.number}] источник вне проекта`;
  return [
    `[${citation.number}] ${citedSource(citation)}`,
    citation.commit === null ? "коммит неизвестен" : `коммит ${citation.commit}`,
    citation.built_at,
  ]
    .filter((part) => part !== null)
    .join(" · ");
}

/** "Сверка: документация [1][3] ↔ код [2]" — only when the answer leans on at least two sides. */
function comparisonLine(citations: Citation[]): string | null {
  const numbers = (kind: PackageKind) =>
    [...new Set(citations.filter((c) => c.kind === kind).map((c) => c.number))]
      .sort((a, b) => a - b)
      .map((n) => `[${n}]`)
      .join("");
  const sides = COMPARED_KINDS.map((kind) => [kind, numbers(kind)] as const).filter(([, cited]) => cited !== "");
  if (sides.length < 2) return null;
  return `Сверка: ${sides.map(([kind, cited]) => `${KIND_NAMES[kind]} ${cited}`).join(" ↔ ")}`;
}

const fileName = (path: string) => path.slice(path.lastIndexOf("/") + 1);

/** "10-20" for the lines of the first range a source stands on; nothing when it has none. */
function sourceLines(source: AnswerSource): string {
  const first = source.lines[0];
  return first === undefined ? "" : `:${first.from}-${first.to}`;
}

/**
 * One chip per file an answer stands on, numbered as its footnotes are in the text: «1 sync.rs». A click shows the
 * file in the tree; a source without a file has an idle chip.
 */
function SourceChips({ sources, onShowFile }: { sources: AnswerSource[]; onShowFile?: (path: string) => void }) {
  if (sources.length === 0) return null;
  return (
    <ul className="source-chips" aria-label="Источники ответа">
      {sources.map((source) => {
        const { path } = source;
        return (
          <li key={source.number}>
            {path === null ? (
              <button type="button" className="source-chip source-chip--unbound" disabled title={UNBOUND_SOURCE}>
                {`${source.number} ${source.package ?? "вне проекта"}`}
              </button>
            ) : (
              <button
                type="button"
                className={`source-chip source-chip--${source.kind ?? "outside"}`}
                title={`${path}${sourceLines(source)}`}
                onClick={() => onShowFile?.(path)}
              >
                {`${source.number} ${fileName(path)}`}
              </button>
            )}
          </li>
        );
      })}
    </ul>
  );
}

function AnswerView({
  answer,
  onOpen,
  onShowFile,
}: {
  answer: ChatAnswer;
  onOpen: OpenCitation;
  onShowFile?: (path: string) => void;
}) {
  const comparison = comparisonLine(answer.citations);
  return (
    <>
      {answer.knowledge_may_be_stale && (
        <p role="status" className="stale">
          {STALE_KNOWLEDGE}
        </p>
      )}
      {comparison && <p className="chat-compare">{comparison}</p>}
      <p className="chat-answer">
        <NotebookText text={answer.answer} citations={answer.citations} onOpen={onOpen} />
      </p>
      <SourceChips sources={answer.sources ?? NO_SOURCES} onShowFile={onShowFile} />
      {answer.citations.length > 0 && (
        <ol className="citations">
          {answer.citations.map((citation, index) => {
            const { kind } = citation;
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

/** A summary an earlier version kept in the chat, as a line leading to its panel; its own words when the file is gone. */
function SummaryLine({ summary, onOpen }: { summary: KeptSummary; onOpen?: (file: string, at: string) => void }) {
  const { file, at } = summary;
  const name = `Сводка ${dayAndTime(at)}`;
  if (file !== null && !summary.fileDeleted) {
    return (
      <button type="button" className="chat-summary" onClick={() => onOpen?.(file, at)}>
        {name}
      </button>
    );
  }
  return (
    <details className="chat-summary-gone">
      <summary>
        {name} · {file === null ? "файл не сохранён" : "файл удалён"}
      </summary>
      <div>
        <NotebookText text={summary.text} />
      </div>
    </details>
  );
}

/**
 * A turn of the feed. An answered question can be the selected answer, whose sources the tree shows: a click or
 * Enter on it selects it.
 */
function TurnView({
  turn,
  selected,
  onSelect,
  onOpen,
  onShowFile,
  onOpenSummary,
}: {
  turn: Turn;
  selected: boolean;
  onSelect: () => void;
  onOpen: OpenCitation;
  onShowFile?: (path: string) => void;
  onOpenSummary?: (file: string, at: string) => void;
}) {
  if (turn.kind === "document") {
    return (
      <li className="chat-turn chat-mark">
        <p>
          Оформлен документ <code>{turn.question}</code>
        </p>
      </li>
    );
  }
  if (turn.summary !== undefined) {
    return (
      <li className="chat-turn chat-mark">
        <SummaryLine summary={turn.summary} onOpen={onOpenSummary} />
      </li>
    );
  }
  if (turn.kind === "edits") {
    return (
      <li className="chat-turn chat-mark">
        <p>{turn.question}</p>
      </li>
    );
  }
  if (turn.kind === "task") {
    return (
      <li className="chat-turn">
        <div className="chat-mine">
          <p className="chat-asked-of">{TASK_CAPTION}</p>
          <p className="chat-question">{turn.question}</p>
        </div>
      </li>
    );
  }
  return (
    <li className="chat-turn">
      <div className="chat-mine">
        <p className="chat-asked-of">{turn.askedOf}</p>
        <p className="chat-question">{turn.question}</p>
      </div>
      <div
        className={`chat-reply${selected ? " chat-reply--selected" : ""}`}
        {...(isSelectable(turn)
          ? {
              role: "group",
              "aria-label": `Ответ на «${turn.question}»`,
              "aria-current": selected ? ("true" as const) : undefined,
              tabIndex: 0,
              onClick: onSelect,
              onKeyDown: (event: KeyboardEvent<HTMLDivElement>) => {
                if (event.target === event.currentTarget && (event.key === "Enter" || event.key === " ")) {
                  event.preventDefault();
                  onSelect();
                }
              },
            }
          : {})}
      >
        {turn.state === "pending" && (
          <p role="status" className="chat-wait">
            {QUESTION_WAIT}
          </p>
        )}
        {turn.state === "answered" && <AnswerView answer={turn.answer} onOpen={onOpen} onShowFile={onShowFile} />}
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

type Kept =
  | { kind: "question"; question: string; answer: ChatAnswer }
  | { kind: "summary"; summary: KeptSummary }
  | { kind: "document"; path: string }
  | { kind: "edits"; summary: string }
  | { kind: "task"; text: string };

/**
 * The kept discussion in order: each question with the answer after it, the summaries, and the marks of documents
 * and edits written; a remark without its pair is left out.
 */
function keptRemarks(discussion: Discussion): Kept[] {
  const remarks = discussion.remarks;
  return remarks.flatMap((remark, index): Kept[] => {
    if (remark.kind === "document") return [{ kind: "document", path: remark.text }];
    if (remark.kind === "edits") return [{ kind: "edits", summary: remark.text }];
    if (remark.kind === "task") return [{ kind: "task", text: remark.text }];
    if (remark.kind === "summary") {
      return [
        {
          kind: "summary",
          summary: { text: remark.text, at: remark.at, file: remark.file ?? null, fileDeleted: remark.file_deleted === true },
        },
      ];
    }
    const next = remarks[index + 1];
    if (remark.kind !== "question" || next?.kind !== "answer") return [];
    return [
      {
        kind: "question",
        question: remark.text,
        answer: { answer: next.text, citations: next.citations, sources: next.sources },
      },
    ];
  });
}

/** An answered question: the answers whose sources the tree can show. */
function isSelectable(turn: Turn): turn is Turn & { kind: "question"; state: "answered" } {
  return turn.kind === "question" && turn.state === "answered";
}

/** Whether the discussion keeps the turn, so that reading it again brings the turn back. */
function isKept(turn: Turn): boolean {
  return turn.kind !== "question" || turn.state === "answered";
}

/**
 * A folder's turns with its kept ones replaced by `kept`, which come first; the questions still waiting or left
 * unanswered stay: the discussion holds none of them.
 */
function withKept(turns: Turn[], folder: string, kept: Turn[]): Turn[] {
  const stays = turns.filter((turn) => turn.project !== folder || !isKept(turn));
  return [...kept, ...stays];
}

function documentTurn(id: number, project: string, path: string, caption: string): Turn {
  return { id, kind: "document", project, question: path, askedOf: caption, state: "written" };
}

function editsTurn(id: number, project: string, summary: string, caption: string): Turn {
  return { id, kind: "edits", project, question: summary, askedOf: caption, state: "written" };
}

function taskTurn(id: number, project: string, task: string): Turn {
  return { id, kind: "task", project, question: task, askedOf: TASK_CAPTION, state: "written" };
}

function summaryTurn(id: number, project: string, summary: KeptSummary, caption: string): Turn {
  return { id, kind: "summary", project, question: "", askedOf: caption, summary, state: "written" };
}

/** The path being typed or picked for a document, and why the last try was refused. */
type DraftForm = { path: string; failure: string | null };

/** The project's documents a draft may rewrite, offered in the form beside a new path. */
type Draftable = { state: "loading" } | { state: "listed"; paths: string[] } | { state: "failed"; message: string };

/** A draft the app is writing for the project that this panel did not ask for: another chat or window did. */
type PickedUp = { stage: CreationStage };

/**
 * One chat of the project's discussion with its notebook. The window opens it anew for each chat (its `key`), so `chat`
 * never changes under a mounted panel. The selected answer — the last one until a click picks another — reports its
 * sources through `onSourcesChange` (null while there is no answer); a click on a source's chip asks `onShowFile` to
 * show its file; `onChatChanged` hears, with the chat's id and whether this panel is still open, of every remark kept
 * in it, which may rename or reorder it in the list; `reread` counts the window's requests to read the chat again, such
 * as when an answer came for it while another panel was open.
 * `blocked` holds asking while the provider choice is still being saved, `notebookBusy` while the project's summary or
 * analysis runs; `onAsking` hears whether a question waits, which holds those in turn. `consentMissing` holds drafting
 * a document, which sends the discussion and the project's quotes; `onDocumentWritten` hears of every document written
 * into the project. With the edit model's consent `unasked`, «Внести договорённости в проект» first awaits
 * `onAskEditModelConsent` and runs only on a yes.
 * With `onActions` the document («Документ») is not drawn here: the window hears it as an action of the feed's row,
 * with the draft being written now, and starts it through its `run`. `onCreated` hears of every document written.
 * `onOpenSummary` shows a summary an earlier version kept here in the feed's panel.
 */
export function ChatPanel({
  root,
  chat,
  provider,
  blocked = false,
  notebookBusy = false,
  consentMissing = false,
  editModelConsent = "given",
  onAskEditModelConsent,
  onDocumentWritten,
  onSourcesChange,
  onShowFile,
  onChatChanged,
  reread = 0,
  onActions,
  onCreated,
  onAsking,
  onOpenSummary,
  onLoginRequired,
  loginRestored = 0,
  prefill,
}: {
  root: string;
  chat: string;
  provider: Provider | null;
  blocked?: boolean;
  notebookBusy?: boolean;
  consentMissing?: boolean;
  editModelConsent?: EditModelConsent;
  onAskEditModelConsent?: () => Promise<boolean>;
  onDocumentWritten?: () => void;
  onSourcesChange?: (sources: AnswerSource[] | null) => void;
  onShowFile?: (path: string) => void;
  onChatChanged?: (chat: string, panelOpen: boolean) => void;
  reread?: number;
  onActions?: (set: ActionSet) => void;
  onCreated?: () => void;
  onAsking?: (asking: boolean) => void;
  onOpenSummary?: (file: string, at: string) => void;
  /** A question met an expired login the app could not repair: the window asks the person to log in. */
  onLoginRequired?: () => void;
  /** Grows with each login made over the window; a question waiting for it then goes again. */
  loginRestored?: number;
  prefill?: PrefillRequest;
}) {
  const editModelConsentMissing = editModelConsent === "missing";
  const [question, setQuestion] = useState("");
  const prefillId = prefill?.id;
  const prefillText = useRef(prefill?.text);
  prefillText.current = prefill?.text;
  useEffect(() => {
    if (prefillId === undefined || prefillText.current === undefined) return;
    setQuestion(prefillText.current);
    document.getElementById("chat-question")?.focus();
  }, [prefillId]);
  /** The question refused for the login and the `loginRestored` it met: sent again once a later login is made. */
  const waitingForLogin = useRef<{ asked: string; since: number } | null>(null);
  const loginRestoredNow = useRef(loginRestored);
  loginRestoredNow.current = loginRestored;
  /** The task typed on the chip of an empty chat; null while its field is folded. */
  const [task, setTask] = useState<string | null>(null);
  const taskChip = useRef<HTMLButtonElement>(null);
  const refocusChip = useRef(false);

  useEffect(() => {
    if (task !== null || !refocusChip.current) return;
    refocusChip.current = false;
    taskChip.current?.focus();
  }, [task]);

  useEffect(() => setTask(null), [root, chat]);
  const [turns, setTurns] = useState<Turn[]>([]);
  const [opened, setOpened] = useState<Opened | null>(null);
  const [discussionError, setDiscussionError] = useState<string | null>(null);
  const [selectedId, setSelectedId] = useState<number | null>(null);
  const [draftForm, setDraftForm] = useState<DraftForm | null>(null);
  const [drafting, setDrafting] = useState(false);
  const [draftWait, setDraftWait] = useState(DRAFT_WAIT);
  const [draftStage, setDraftStage] = useState<CreationStage>("sending");
  const [draftStartedAt, setDraftStartedAt] = useState(0);
  const [shownDraft, setShownDraft] = useState<ShownDraft | null>(null);
  const [draftable, setDraftable] = useState<Draftable>({ state: "loading" });
  /** The folder edits are being proposed for: its run neither shows nor holds anything in another folder. */
  const [proposingFor, setProposingFor] = useState<string | null>(null);
  const [shownEdits, setShownEdits] = useState<EditProposal | null>(null);
  const [editsFailure, setEditsFailure] = useState<string | null>(null);
  /** The draft the person stopped; the window tells it for `NOTICE_MS`. */
  const [notice, setNotice] = useState<StopNotice | null>(null);
  const [pickedUp, setPickedUp] = useState<PickedUp | null>(null);
  const followsDraft = pickedUp !== null;
  useEffect(() => {
    if (notice === null) return;
    const shown = setTimeout(() => setNotice(null), NOTICE_MS);
    return () => clearTimeout(shown);
  }, [notice]);
  /** The folder whose run «Отменить» was pressed for: the refusal that run ends with is the person's own doing. */
  const cancelledFor = useRef<string | null>(null);
  const lastListing = useRef(0);
  /** The path of a draft sent back for rework, offered again by the next «Оформить документ». */
  const reworkPath = useRef("");
  const lastId = useRef(0);
  const lastOpen = useRef(0);
  /** Drafts this panel started, so the app's answer of what runs is not taken for another's. */
  const draftStarts = useRef(0);
  const scroller = useRef<HTMLDivElement>(null);
  const [rereads, setRereads] = useState(0);
  /** Questions answered in each folder, so a read that overlapped one is known to be stale. */
  const answeredIn = useRef<Record<string, number>>({});
  /** Folders whose read came while a question there still waited: read again once it is answered. */
  const deferredReads = useRef(new Set<string>());
  const turnsNow = useRef(turns);
  turnsNow.current = turns;
  const project = root.trim();
  const shownProject = useRef(project);
  shownProject.current = project;
  const shownChat = useRef(chat);
  shownChat.current = chat;
  /** The folders whose task is on its way to the edit model: a read of their discussion waits for it. */
  const taskRuns = useRef(new Set<string>());
  /** The project and chat whose discussion was last read, so an empty chat is told from one still loading. */
  const [readFor, setReadFor] = useState<string | null>(null);
  const shownTurns = turns.filter((turn) => turn.project === project);
  const answerTurns = shownTurns.filter(isSelectable);
  const selectedTurn = answerTurns.find((turn) => turn.id === selectedId) ?? answerTurns[answerTurns.length - 1] ?? null;
  const selectedSources = selectedTurn === null ? null : (selectedTurn.answer.sources ?? NO_SOURCES);
  const alive = useRef(true);
  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
    };
  }, []);
  const reportSources = useRef(onSourcesChange);
  reportSources.current = onSourcesChange;
  const waiting = shownTurns.some((turn) => turn.state === "pending");
  const draftingAnywhere = drafting || pickedUp !== null;
  /** What the panel itself is drafting now, so the app's answer of what runs is not picked up as another's. */
  const draftingNow = useRef(drafting);
  draftingNow.current = drafting;
  const canAsk = !waiting && !blocked && !notebookBusy && project !== "";
  const proposing = proposingFor === project;
  const editing = proposing || shownEdits !== null;
  const discussed = shownTurns.some(isKept);
  const canDraft =
    !waiting &&
    !blocked &&
    project !== "" &&
    !consentMissing &&
    !draftingAnywhere &&
    draftForm === null &&
    shownDraft === null &&
    !editing &&
    discussed;
  const draftDescription =
    [consentMissing && DRAFT_NO_CONSENT_ID, project !== "" && !discussed && DRAFT_EMPTY_ID].filter(Boolean).join(" ") ||
    undefined;
  /** Stops the draft written here for the project shown now; writing it to disk is not stopped. */
  const stopNow = useRef(() => {});
  stopNow.current = () => void cancelCreation(project, "draft").catch(() => {});
  /**
   * Stops the draft this panel picked up. Its command ran elsewhere, so no refusal comes back here to tell of it: once
   * the app took the stop, the panel lets it go at once, so «Запустить снова» is not held while the app unwinds it, and
   * tells it itself.
   */
  const stopPickedUp = useRef(() => {});
  stopPickedUp.current = () => {
    cancelCreation(project, "draft")
      .then(() => {
        setPickedUp(null);
        setNotice(stoppedNotice(CANCELLED_TEXT));
      })
      .catch(() => {});
  };
  const creatingNow: Creating | null = drafting
    ? { kind: "doc", stage: draftStage, startedAt: draftStartedAt, stop: () => stopNow.current() }
    : shownDraft?.writing
      ? { kind: "doc", stage: "saving", startedAt: draftStartedAt }
      : pickedUp !== null
        ? { kind: "doc", stage: pickedUp.stage, startedAt: null, stop: () => stopPickedUp.current() }
        : null;
  /** Kept while its fields stay, so a poll that changed nothing does not tell the window again. */
  const creating = useMemo(
    () => (creatingNow === null ? [] : [creatingNow]),
    [creatingNow?.stage, creatingNow?.startedAt, creatingNow?.stop === undefined],
  );
  const chatEmpty = project !== "" && !discussed;
  /** The row's action starts through these, so a `run` the window keeps always reaches the panel as it is now. */
  const runs = useRef({ doc: () => {}, again: () => {} });
  runs.current = { doc: openDraftForm, again: () => (draftForm !== null ? void draftAt(draftForm) : openDraftForm()) };
  const actionSet = useMemo(
    (): ActionSet => ({
      actions: [
        {
          kind: "doc",
          caption: DRAFT_CAPTION,
          label: DRAFT_SLOT_LABEL,
          hints: [...(consentMissing ? [DRAFT_NO_CONSENT_TEXT] : []), ...(chatEmpty ? [DRAFT_EMPTY_TEXT] : [])],
          disabled: !canDraft,
          run: () => runs.current.doc(),
        },
      ],
      creating,
      notice,
    }),
    [canDraft, consentMissing, chatEmpty, creating, notice],
  );
  const inRow = onActions !== undefined;
  const reportActions = useRef(onActions);
  reportActions.current = onActions;
  useEffect(() => {
    reportActions.current?.(actionSet);
  }, [actionSet]);
  useEffect(() => () => reportActions.current?.(NO_ACTIONS), []);
  const reportCreated = useRef(onCreated);
  reportCreated.current = onCreated;
  const editsElapsed = useElapsedSeconds(proposing);
  const editsSpendSubscription = provider === "notebooklm";
  const editsDescription =
    [
      editsSpendSubscription && EDITS_COST_ID,
      editModelConsentMissing && EDITS_NO_CONSENT_ID,
    ]
      .filter(Boolean)
      .join(" ") || undefined;
  const canProposeEdits =
    !waiting &&
    !blocked &&
    project !== "" &&
    discussed &&
    (editModelConsent === "given" || editModelConsent === "unasked") &&
    !editing &&
    !draftingAnywhere &&
    draftForm === null &&
    shownDraft === null;
  /** An empty chat starts from chips; once anything is in it, «Внести договорённости в проект» takes their place. */
  const read = readFor === `${project}\n${chat}`;
  const starting = project !== "" && read && !discussed;
  const canProposeTask =
    !waiting &&
    !blocked &&
    starting &&
    (editModelConsent === "given" || editModelConsent === "unasked") &&
    !editing &&
    !draftingAnywhere &&
    draftForm === null &&
    shownDraft === null;

  useEffect(() => {
    setDraftForm(null);
    setShownDraft(null);
    setShownEdits(null);
    setEditsFailure(null);
    reworkPath.current = "";
    if (project === "") return;
    let cancelled = false;
    const startsAtOpen = draftStarts.current;
    creationsRunning(project)
      .then((kinds) => {
        if (cancelled || draftStarts.current !== startsAtOpen || draftingNow.current) return;
        if (kinds.includes("draft")) setPickedUp({ stage: "sending" });
      })
      .catch(() => {});
    return () => {
      cancelled = true;
      setPickedUp(null);
    };
  }, [project]);

  /** The draft the app kept for this chat, finished while no panel of the chat waited for it. */
  function showKeptDraft(folder: string, kept: string) {
    finishedDraft(folder, kept)
      .then((draft) => {
        if (draft === null || shownProject.current !== folder || shownChat.current !== kept) return;
        setShownDraft((current) => current ?? { draft, writing: false, failure: null });
      })
      .catch(() => {});
  }

  useEffect(() => {
    if (project !== "") showKeptDraft(project, chat);
  }, [project, chat]);

  /** Follows the draft picked up, each second: its stage from the discussion's step, and its end: kept for its chat. */
  useEffect(() => {
    if (!followsDraft || project === "") return;
    let stopped = false;
    let poll: ReturnType<typeof setTimeout> | undefined;
    function look() {
      Promise.all([creationsRunning(project), discussionStep(project)])
        .then(([kinds, step]) => {
          if (stopped) return;
          if (!kinds.includes("draft")) {
            setPickedUp(null);
            showKeptDraft(project, chat);
            return;
          }
          setPickedUp((current) => current && { stage: discussionStage(step, current.stage) });
          poll = setTimeout(look, STEP_POLL_MS);
        })
        .catch(() => {
          if (!stopped) poll = setTimeout(look, STEP_POLL_MS);
        });
    }
    look();
    return () => {
      stopped = true;
      clearTimeout(poll);
    };
  }, [followsDraft, project]);

  const reportAsking = useRef(onAsking);
  reportAsking.current = onAsking;
  useEffect(() => {
    reportAsking.current?.(waiting);
  }, [waiting]);
  useEffect(() => () => reportAsking.current?.(false), []);

  useEffect(() => {
    reportSources.current?.(selectedSources);
  }, [selectedSources]);

  useEffect(() => {
    setDiscussionError(null);
    if (project === "") return;
    let cancelled = false;
    const caption = askedOf(project, provider);
    const answeredBefore = answeredIn.current[project] ?? 0;
    readDiscussion(project, chat)
      .then((discussion) => {
        if (cancelled) return;
        if ((answeredIn.current[project] ?? 0) !== answeredBefore) {
          setRereads((count) => count + 1);
          return;
        }
        const waitsHere =
          taskRuns.current.has(project) ||
          turnsNow.current.some((turn) => turn.project === project && turn.state === "pending");
        if (waitsHere) {
          deferredReads.current.add(project);
          return;
        }
        const kept: Turn[] = keptRemarks(discussion).map((remark): Turn => {
          if (remark.kind === "document") return documentTurn(++lastId.current, project, remark.path, caption);
          if (remark.kind === "edits") return editsTurn(++lastId.current, project, remark.summary, caption);
          if (remark.kind === "task") return taskTurn(++lastId.current, project, remark.text);
          if (remark.kind === "summary") return summaryTurn(++lastId.current, project, remark.summary, caption);
          return {
            id: ++lastId.current,
            kind: "question",
            project,
            question: remark.question,
            askedOf: caption,
            state: "answered",
            answer: remark.answer,
          };
        });
        setTurns((current) => withKept(current, project, kept));
        setReadFor(`${project}\n${chat}`);
      })
      .catch((failure) => {
        if (cancelled) return;
        setTurns((current) => withKept(current, project, []));
        setReadFor(`${project}\n${chat}`);
        if (!isCommandError(failure, "root_not_found")) setDiscussionError(errorMessage(failure));
      });
    return () => {
      cancelled = true;
    };
  }, [project, chat, provider, rereads, reread]);

  useEffect(() => {
    const history = scroller.current;
    if (history) history.scrollTop = history.scrollHeight;
  }, [turns]);

  function settle(id: number, outcome: Outcome) {
    setTurns((current) => current.map((turn) => (turn.id === id ? { ...turn, ...outcome } : turn)));
  }

  /**
   * Adds the question as a pending turn and settles it with what `run` brings. One refused for the login leaves no turn:
   * it waits in the box for the login over the window and goes again as a new one.
   */
  async function start(shown: string, run: () => Promise<Outcome>) {
    const id = ++lastId.current;
    setEditsFailure(null);
    setTurns((current) => [
      ...current,
      { id, kind: "question", project, question: shown, askedOf: askedOf(project, provider), state: "pending" },
    ]);
    try {
      settle(id, await run());
    } catch (failure) {
      if (isCommandError(failure, "login_required") || isCommandError(failure, "cancelled")) {
        setTurns((current) => current.filter((turn) => turn.id !== id));
        return;
      }
      settle(id, { state: "failed", message: errorMessage(failure), notSynced: isCommandError(failure, "not_synced") });
    }
  }

  async function handleSubmit(event: FormEvent) {
    event.preventDefault();
    const asked = question.trim();
    if (asked === "" || !canAsk) return;
    if (waitingForLogin.current?.asked === asked) waitingForLogin.current = null;
    setQuestion("");
    await askQuestion(asked);
  }

  /** Asks the notebook `asked`, typed in the field or offered on a chip of an empty chat. */
  async function askQuestion(asked: string) {
    if (!canAsk) return;
    const askedFor = project;
    await start(asked, async () => {
      try {
        const answer = await askInDiscussion(askedFor, chat, asked);
        answeredIn.current[askedFor] = (answeredIn.current[askedFor] ?? 0) + 1;
        setSelectedId(null);
        onChatChanged?.(chat, alive.current);
        return { state: "answered", answer };
      } catch (failure) {
        const loginRequired = isCommandError(failure, "login_required");
        if ((loginRequired || isCommandError(failure, "refused")) && shownProject.current === askedFor) {
          setQuestion((typed) => (typed === "" ? asked : typed));
        }
        if (loginRequired) {
          waitingForLogin.current = { asked, since: loginRestoredNow.current };
          onLoginRequired?.();
        }
        throw failure;
      }
    });
    rereadIfDeferred(askedFor);
  }

  /** After a later login the refused question goes once the chat can ask; until then its text stays in the box. */
  useEffect(() => {
    const refused = waitingForLogin.current;
    if (refused === null || loginRestored <= refused.since) return;
    if (!canAsk) {
      setQuestion((typed) => (typed === "" ? refused.asked : typed));
      return;
    }
    waitingForLogin.current = null;
    setQuestion((typed) => (typed === refused.asked ? "" : typed));
    void askQuestion(refused.asked);
  }, [loginRestored, canAsk]);

  /** Tells `onStep`, until stopped, the step of the folder's draft now, null while none is told. */
  function watchDiscussionStep(folder: string, onStep: (step: DiscussionStep | null) => void): () => void {
    let stopped = false;
    let poll: ReturnType<typeof setTimeout> | undefined;
    function pollStep() {
      discussionStep(folder)
        .then((step) => {
          if (!stopped) onStep(step);
        })
        .catch(() => {})
        .finally(() => {
          if (!stopped) poll = setTimeout(pollStep, STEP_POLL_MS);
        });
    }
    pollStep();
    return () => {
      stopped = true;
      clearTimeout(poll);
    };
  }

  function rereadIfDeferred(folder: string) {
    if (deferredReads.current.delete(folder) && shownProject.current === folder) setRereads((count) => count + 1);
  }

  /** The documents to rewrite are read anew each time the form opens, so a file written since is offered too. */
  function openDraftForm() {
    if (!canDraft) return;
    setDraftForm({ path: reworkPath.current, failure: null });
    const listing = ++lastListing.current;
    const listedFor = project;
    setDraftable({ state: "loading" });
    draftableDocuments(listedFor)
      .then((paths) => {
        if (lastListing.current === listing && shownProject.current === listedFor) setDraftable({ state: "listed", paths });
      })
      .catch((failure) => {
        if (lastListing.current === listing && shownProject.current === listedFor) {
          setDraftable({ state: "failed", message: errorMessage(failure) });
        }
      });
  }

  /** What the window tells of a stopped draft; starting again clears it and drafts as the form is now. */
  function stoppedNotice(told: string): StopNotice {
    return {
      kind: "doc",
      told,
      at: Date.now(),
      again: () => {
        setNotice(null);
        runs.current.again();
      },
    };
  }

  function submitDraft(event: FormEvent) {
    event.preventDefault();
    void draftAt(draftForm);
  }

  /** A refusal keeps the form open with the path as typed; a draft that comes for a folder no longer shown is dropped. */
  async function draftAt(form: DraftForm | null) {
    if (form === null || drafting) return;
    const path = form.path.trim();
    if (path === "") return;
    const draftedFor = project;
    draftStarts.current += 1;
    setNotice(null);
    setDrafting(true);
    setDraftStartedAt(Date.now());
    setDraftWait(DRAFT_WAIT);
    setDraftStage("sending");
    setDraftForm({ path: form.path, failure: null });
    const stopWatching = watchDiscussionStep(draftedFor, (step) => {
      setDraftWait(draftWaitAt(step));
      setDraftStage((current) => discussionStage(step, current));
    });
    try {
      const draft = await draftDocument(draftedFor, chat, path);
      if (shownProject.current !== draftedFor) return;
      setDraftForm(null);
      setShownDraft({ draft, writing: false, failure: null });
    } catch (failure) {
      if (isCommandError(failure, "cancelled")) {
        setNotice(stoppedNotice(errorMessage(failure)));
      } else if (shownProject.current === draftedFor) {
        setDraftForm((form) => form && { ...form, failure: errorMessage(failure) });
      }
    } finally {
      stopWatching();
      setDrafting(false);
    }
  }

  /** Counts as an answer for a read of the discussion that overlaps it, so that read does not drop the mark. */
  async function writeShownDraft() {
    if (shownDraft === null || shownDraft.writing) return;
    const { draft } = shownDraft;
    const writtenFor = project;
    setShownDraft({ draft, writing: true, failure: null });
    try {
      await writeDraft(writtenFor, chat, draft);
      answeredIn.current[writtenFor] = (answeredIn.current[writtenFor] ?? 0) + 1;
      onChatChanged?.(chat, alive.current);
      reworkPath.current = "";
      setTurns((current) => [
        ...current,
        documentTurn(++lastId.current, writtenFor, draft.path, askedOf(writtenFor, provider)),
      ]);
      if (shownProject.current === writtenFor) setShownDraft(null);
      onDocumentWritten?.();
      reportCreated.current?.();
    } catch (failure) {
      if (shownProject.current === writtenFor) setShownDraft({ draft, writing: false, failure: errorMessage(failure) });
    }
  }

  /** Closed without writing: the app forgets the draft it kept for the chat. */
  function closeDraft(rework: boolean) {
    if (shownDraft === null || shownDraft.writing) return;
    reworkPath.current = rework ? shownDraft.draft.path : "";
    setShownDraft(null);
    void forgetDraft(project, chat).catch(() => {});
  }

  /**
   * Proposes edits from the task typed on the chip of an empty chat. The task shows in the chat at once, as the app
   * keeps it; a refusal before it was kept (consent, a run going on) is set right by reading the chat again.
   */
  async function proposeTask(event: FormEvent) {
    event.preventDefault();
    const typed = task?.trim() ?? "";
    if (typed === "" || !canProposeTask) return;
    const proposedFor = project;
    const proposedIn = chat;
    const stillShown = () => shownProject.current === proposedFor && shownChat.current === proposedIn;
    if (editModelConsent === "unasked") {
      const allowed = (await onAskEditModelConsent?.()) ?? false;
      if (!allowed || !stillShown()) return;
    }
    setTask(null);
    setTurns((current) => [...current, taskTurn(++lastId.current, proposedFor, typed)]);
    cancelledFor.current = null;
    taskRuns.current.add(proposedFor);
    setProposingFor(proposedFor);
    setEditsFailure(null);
    try {
      const proposal = await proposeTaskEdits(proposedFor, proposedIn, typed);
      answeredIn.current[proposedFor] = (answeredIn.current[proposedFor] ?? 0) + 1;
      onChatChanged?.(proposedIn, alive.current);
      if (stillShown()) setShownEdits(proposal);
    } catch (failure) {
      const cancelledHere = cancelledFor.current === proposedFor;
      if (stillShown() && !cancelledHere) {
        setEditsFailure(errorMessage(failure));
        setTask(typed);
      }
      setRereads((count) => count + 1);
    } finally {
      taskRuns.current.delete(proposedFor);
      cancelledFor.current = null;
      setProposingFor((running) => (running === proposedFor ? null : running));
      rereadIfDeferred(proposedFor);
    }
  }

  function foldTask() {
    refocusChip.current = true;
    setTask(null);
  }

  /** A proposal or refusal that comes for a folder no longer shown is dropped, and so is the end of a run cancelled here. */
  async function proposeShownEdits() {
    if (!canProposeEdits) return;
    const proposedFor = project;
    if (editModelConsent === "unasked") {
      const allowed = (await onAskEditModelConsent?.()) ?? false;
      if (!allowed || shownProject.current !== proposedFor) return;
    }
    cancelledFor.current = null;
    setProposingFor(proposedFor);
    setEditsFailure(null);
    const proposedIn = chat;
    const stillShown = () => shownProject.current === proposedFor && shownChat.current === proposedIn;
    try {
      const proposal = await proposeEdits(proposedFor, proposedIn);
      if (stillShown()) setShownEdits(proposal);
    } catch (failure) {
      const cancelledHere = cancelledFor.current === proposedFor;
      if (stillShown() && !cancelledHere) setEditsFailure(errorMessage(failure));
    } finally {
      cancelledFor.current = null;
      setProposingFor((running) => (running === proposedFor ? null : running));
    }
  }

  /**
   * Writes the accepted edits of the list shown and puts the outcome into the feed, counted as an answer for a read of
   * the discussion that overlaps it; a refusal reaches the list, which says why.
   */
  async function writeShownEdits(proposal: EditProposal, accepted: number[], rejected: number[]) {
    const writtenFor = project;
    const written = await writeEdits(writtenFor, chat, proposal, accepted, rejected);
    answeredIn.current[writtenFor] = (answeredIn.current[writtenFor] ?? 0) + 1;
    onChatChanged?.(chat, alive.current);
    setTurns((current) => [
      ...current,
      editsTurn(++lastId.current, writtenFor, written.summary, askedOf(writtenFor, provider)),
    ]);
    onDocumentWritten?.();
    return written;
  }

  /** A cancel that did not reach the app leaves the run's own end to be shown. */
  function cancelShownEdits() {
    if (!proposing) return;
    const cancelled = project;
    cancelledFor.current = cancelled;
    cancelEdits(cancelled).catch(() => {
      if (cancelledFor.current === cancelled) cancelledFor.current = null;
    });
  }

  /**
   * Shows what `open` reads, titled `title` until it is read; a reply to an earlier opening is dropped. `root` is given
   * for a file of the project, whose problems are then shown too.
   */
  async function openView(title: string, cited: string | null, open: () => Promise<DocumentView>, root?: string) {
    const id = ++lastOpen.current;
    setOpened({ state: "loading", title, cited });
    try {
      const view = await open();
      if (id === lastOpen.current) setOpened({ state: "shown", view, cited, root });
    } catch (failure) {
      if (id === lastOpen.current) setOpened({ state: "failed", title, message: errorMessage(failure) });
    }
  }

  function openCited({ package: pkg, cited_text: cited }: Citation) {
    if (pkg !== null) void openView(pkg, cited, () => openCitation(project, pkg, cited), project);
  }

  function closeDocument() {
    lastOpen.current++;
    setOpened(null);
  }

  const draft = (
    <>
      <button
        type="button"
        className="chat-prepared-button"
        disabled={!canDraft}
        aria-describedby={draftDescription}
        onClick={openDraftForm}
      >
        {DRAFT_LABEL}
      </button>
      {consentMissing && (
        <p id={DRAFT_NO_CONSENT_ID} className="hint">
          {DRAFT_NO_CONSENT_TEXT}
        </p>
      )}
      {chatEmpty && (
        <p id={DRAFT_EMPTY_ID} className="hint">
          {DRAFT_EMPTY_TEXT}
        </p>
      )}
    </>
  );

  return (
    <section aria-label="Чат с блокнотом" className="chat">
      <h2>Чат с блокнотом</h2>
      <div className="chat-scroll" ref={scroller}>
        {discussionError !== null && (
          <p role="alert" className="error">
            {discussionError}
          </p>
        )}
        {shownTurns.length === 0 ? (
          discussionError === null && (
            <div className="chat-empty">
              <p className="chat-empty-title">Спросите о проекте</p>
              <p className="chat-empty-sub">Ответ придёт со сносками на документацию и код.</p>
            </div>
          )
        ) : (
          <ol className="chat-history">
            {shownTurns.map((turn) => (
              <TurnView
                key={turn.id}
                turn={turn}
                selected={turn.id === selectedTurn?.id}
                onSelect={() => setSelectedId(turn.id)}
                onOpen={openCited}
                onShowFile={onShowFile}
                onOpenSummary={onOpenSummary}
              />
            ))}
          </ol>
        )}
      </div>
      <div className="chat-prepared">
        {!inRow && draft}
        {starting ? (
          <div role="group" aria-label="С чего начать" className="chat-starters">
            <button
              ref={taskChip}
              type="button"
              className="chat-prepared-button"
              aria-expanded={task !== null}
              aria-describedby={editsDescription}
              disabled={!canProposeTask}
              onClick={() => (task === null ? setTask("") : foldTask())}
            >
              {TASK_CHIP}
            </button>
            {STARTER_QUESTIONS.map((starter) => (
              <button
                key={starter}
                type="button"
                className="chat-prepared-button"
                disabled={!canAsk}
                onClick={() => void askQuestion(starter)}
              >
                {starter}
              </button>
            ))}
          </div>
        ) : (
          (read || project === "") && (
            <button
              type="button"
              className="chat-prepared-button"
              disabled={!canProposeEdits}
              aria-describedby={editsDescription}
              onClick={() => void proposeShownEdits()}
            >
              {EDITS_LABEL}
            </button>
          )
        )}
        {starting && task !== null && (
          <form
            className="chat-task"
            onSubmit={(event) => void proposeTask(event)}
            onKeyDown={(event) => {
              if (event.key !== "Escape") return;
              event.stopPropagation();
              foldTask();
            }}
          >
            <textarea
              autoFocus
              rows={2}
              aria-label={TASK_LABEL}
              placeholder={TASK_LABEL}
              value={task}
              onChange={(event) => setTask(event.currentTarget.value)}
            />
            <div className="chat-task-actions">
              <button type="button" className="button-quiet" onClick={foldTask}>
                Отмена
              </button>
              <button type="submit" className="button-primary" disabled={task.trim() === "" || !canProposeTask}>
                Предложить правки
              </button>
            </div>
          </form>
        )}
        {editsSpendSubscription && (
          <p id={EDITS_COST_ID} className="chat-prepared-note">
            {EDITS_COST}
          </p>
        )}
        {editModelConsentMissing && (
          <p id={EDITS_NO_CONSENT_ID} className="hint">
            {EDITS_NO_CONSENT}
          </p>
        )}
        {proposing && (
          <div className="chat-run">
            <p role="status" className="chat-wait">
              <span>{EDITS_WAIT}</span> · {formatElapsed(editsElapsed)}
            </p>
            <button type="button" onClick={cancelShownEdits}>
              Отменить
            </button>
          </div>
        )}
        {editsFailure !== null && (
          <p role="alert" className="error">
            {editsFailure}
          </p>
        )}
      </div>
      {draftForm !== null && (
        <form className="draft-form" onSubmit={submitDraft}>
          {draftable.state === "listed" && draftable.paths.length > 0 && (
            <>
              <label htmlFor="draft-existing">Существующий документ</label>
              <select
                id="draft-existing"
                value={draftable.paths.includes(draftForm.path.trim()) ? draftForm.path.trim() : ""}
                disabled={drafting}
                onChange={(event) => setDraftForm({ path: event.currentTarget.value, failure: null })}
              >
                <option value="">— новый документ —</option>
                {draftable.paths.map((path) => (
                  <option key={path} value={path}>
                    {path}
                  </option>
                ))}
              </select>
            </>
          )}
          {draftable.state === "loading" && (
            <p role="status" className="chat-prepared-note">
              Ищу документы проекта…
            </p>
          )}
          {draftable.state === "failed" && (
            <p role="alert" className="error">
              Список документов не получен: {draftable.message}
            </p>
          )}
          <label htmlFor="draft-path">Путь документа</label>
          <div className="row">
            <input
              id="draft-path"
              value={draftForm.path}
              disabled={drafting}
              placeholder="docs/decision.md"
              onChange={(event) => setDraftForm({ path: event.currentTarget.value, failure: null })}
            />
            <button type="submit" disabled={drafting || draftForm.path.trim() === ""}>
              Оформить
            </button>
            <button type="button" disabled={drafting} onClick={() => setDraftForm(null)}>
              Отмена
            </button>
          </div>
          <p className="chat-prepared-note">
            Существующий .md из списка блокнот перепишет целиком, дифф покажется до записи; новый — в docs/, docs/adr,
            docs/specs, docs/issues или docs/client. Один вопрос блокноту.
          </p>
          {drafting && (
            <p role="status" className="chat-wait">
              {draftWait}
            </p>
          )}
          {draftForm.failure !== null && (
            <p role="alert" className="error">
              {draftForm.failure}
            </p>
          )}
        </form>
      )}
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
          <button type="submit" disabled={!canAsk || question.trim() === ""} title={notebookBusy ? NOTEBOOK_BUSY : undefined}>
            Спросить
          </button>
        </div>
      </form>
      {opened && <DocumentModal opened={opened} onClose={closeDocument} />}
      {shownDraft && (
        <DraftModal
          shown={shownDraft}
          onWrite={() => void writeShownDraft()}
          onRework={() => closeDraft(true)}
          onDiscard={() => closeDraft(false)}
        />
      )}
      {shownEdits && (
        <EditsModal
          proposal={shownEdits}
          onWrite={(accepted, rejected) => writeShownEdits(shownEdits, accepted, rejected)}
          onClose={() => setShownEdits(null)}
        />
      )}
    </section>
  );
}
