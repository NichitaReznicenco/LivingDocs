import { FormEvent, KeyboardEvent, ReactNode, useEffect, useMemo, useRef, useState } from "react";

import {
  AnswerSource,
  Attachment,
  ChatAnswer,
  Citation,
  CreationStage,
  Discussion,
  PackageKind,
  Provider,
  askInDiscussion,
  cancelCreation,
  cancelEdits,
  chatQuestion,
  ChatQuestion,
  creationsRunning,
  Decided,
  Decision,
  discussionStep,
  DiscussionStep,
  draftDocument,
  draftFailure,
  draftableDocuments,
  EditProposal,
  errorMessage,
  finishedDraft,
  forgetDraft,
  isCommandError,
  keepDecisions,
  Mismatch,
  openCitation,
  openPlace,
  Place,
  proposeEdits,
  proposeTaskEdits,
  readDiscussion,
  writeDraft,
  writeEdits,
  Verdict,
} from "./api";
import { AttachmentCards } from "./AttachmentCard";
import { useFileWindow } from "./fileWindow";
import { DocStep, DocWindow, Draftable, ShownDraft } from "./DocWindow";
import { formatElapsed, useElapsedSeconds } from "./elapsed";
import { EditsModal } from "./EditsModal";
import { ActionSet, CANCELLED_TEXT, Creating, NO_ACTIONS, NOTICE_MS, StopNotice, discussionStage } from "./feedActions";
import { KIND_NAMES } from "./kinds";
import { DecisionCard } from "./MismatchDecision";
import { dateAndTime, dayAndTime } from "./moments";

type Outcome =
  | { state: "answered"; answer: ChatAnswer }
  | { state: "written" }
  | { state: "failed"; message: string; notSynced: boolean };

/**
 * The edit model's consent as the window knows it: `unknown` while it is read or could not be, which holds
 * «Внести договорённости в проект» without claiming a refusal; `unasked` lets the button ask for it first.
 * The fake model needs none, so it is `given`.
 */
/** Something to attach to the question, unsent, as «Обсудить» asks; `id` tells a repeated request. */
export type AttachRequest = { attachment: Attachment; id: number };

export type EditModelConsent = "given" | "missing" | "unknown" | "unasked";

/** The notebook's consent; `unknown` holds what sends the project without claiming a refusal, as for the edit model. */
export type NotebookConsent = Exclude<EditModelConsent, "unasked">;

/** A summary an earlier version kept in the chat: its words, its moment, and its file while there is one. */
type KeptSummary = { text: string; at: string; file: string | null; fileDeleted: boolean };

/**
 * `project` is the folder it was asked of. A document turn is the mark of a document written from the discussion, its
 * path in `question`; an edits turn is the outcome of writing edits, its line in `question`; a summary turn is one an
 * earlier version kept; a decision turn says who is right in a mismatch, in a sentence in `question`.
 */
type Turn = {
  id: number;
  kind: "question" | "summary" | "document" | "edits" | "task" | "decision";
  project: string;
  question: string;
  askedOf: string;
  summary?: KeptSummary;
  attached?: Attachment[];
  decision?: Decision & { replaced: boolean };
  /** On a question the app told of and this panel did not ask: the time it was asked at. */
  pickedUp?: string;
} & ({ state: "pending" } | Outcome);

const PROVIDER_NAMES: Record<Provider, string> = {
  fake: "Фейковый",
  notebooklm: "Gemini Notebook",
};

const UNBOUND_SOURCE = "Сноска не привязана к файлу";
const NO_SOURCES: AnswerSource[] = [];
const NO_ATTACHED: Attachment[] = [];
/** Mismatches shown under an answer before the rest is asked for. */
const SHOWN_MISMATCHES = 2;
const STALE_KNOWLEDGE = "Знания могли устареть: последняя синхронизация проекта не удалась.";
const NOT_KEPT = "Ответ не сохранён в чате и пропадёт, когда вы его закроете. Скопируйте ответ, если он нужен.";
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

/** `path` is the file the footnote was led to when its answer came, if any. */
type OpenCitation = (citation: Citation, path?: string | null) => void;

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
  return `${fileName(citation.page.path)}, стр. ${citation.page.page}`;
}

/** «Архитектурные решения · коммит abc1234 · 09.11.2026, 10:00»: the package a quote was in and when it was built. */
function quoteOrigin({ package: pkg, commit, built_at: builtAt }: Citation): string | undefined {
  if (pkg === null) return undefined;
  return [pkg, commit === null ? "коммит неизвестен" : `коммит ${commit}`, builtAt === null ? null : dateAndTime(builtAt)]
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

/** A file an answer stands on and what the answer quotes of it; an answer of an earlier version has no `source`. */
type CitedFile = { number: number; source?: AnswerSource; quotes: Citation[] };

function citedFiles({ sources = NO_SOURCES, citations }: ChatAnswer): CitedFile[] {
  const numbers = new Set([...sources, ...citations].map(({ number }) => number));
  return [...numbers]
    .sort((a, b) => a - b)
    .map((number) => ({
      number,
      source: sources.find((source) => source.number === number),
      quotes: citations.filter((citation) => citation.number === number),
    }));
}

/** The file's name; the package's when no file is known. */
function citedName({ source, quotes }: CitedFile): string {
  const path = source === undefined ? quotes[0].page?.path : source.path;
  return path ? fileName(path) : (source?.package ?? quotes[0]?.package ?? "вне проекта");
}

/**
 * The files an answer stands on, numbered as the footnotes in its text, each named once with its quotes under it. The
 * name opens the file at the first of its lines, a quote opens it at that quote; what leads to no file is idle.
 */
function AnswerSources({ files, onOpenFile, onOpenQuote }: { files: CitedFile[]; onOpenFile: (source: AnswerSource) => void; onOpenQuote: (quote: Citation) => void }) {
  return (
    <ol className="answer-sources" aria-label="Источники ответа">
      {files.map((file) => {
        const { number, source, quotes } = file;
        const kind = source?.kind ?? quotes[0]?.kind ?? null;
        const bound = source === undefined ? kind !== null : source.path !== null;
        const title = !bound ? UNBOUND_SOURCE : source === undefined ? quoteOrigin(quotes[0]) : `${source.path}${sourceLines(source)}`;
        return (
          <li key={number} className={`answer-source answer-source--${bound && kind !== null ? kind : "outside"}`}>
            <button
              type="button"
              className="answer-source-file"
              disabled={!bound}
              title={title}
              onClick={() => (source === undefined ? onOpenQuote(quotes[0]) : onOpenFile(source))}
            >
              <span className="answer-source-number">{number}</span> <span className="answer-source-name">{citedName(file)}</span>{" "}
              {kind !== null && <span className="answer-source-kind">{KIND_NAMES[kind]}</span>}
            </button>
            {quotes.map((quote, index) => (
              <Quote key={index} quote={quote} onOpen={onOpenQuote} />
            ))}
          </li>
        );
      })}
    </ol>
  );
}

function Quote({ quote, onOpen }: { quote: Citation; onOpen: (quote: Citation) => void }) {
  const words = (
    <span className="answer-quote-text">
      {quote.page !== null && <span className="answer-quote-page">стр. {quote.page.page}</span>}
      {quote.page !== null && " "}
      <NotebookText text={quote.cited_text} />
    </span>
  );
  return (
    <blockquote className="answer-quote">
      {quote.kind === null ? (
        words
      ) : (
        <button type="button" title={quoteOrigin(quote)} onClick={() => onOpen(quote)}>
          {words}
        </button>
      )}
    </blockquote>
  );
}

/** What the cards of mismatches in the chat do: open a quoted place, keep who is right, attach to the question. */
type MismatchActions = {
  held: boolean;
  onOpen: (place: Place) => void;
  onDecide: (decision: Decision) => Promise<void>;
  onDiscuss: (attachment: Attachment) => void;
};

const KIND_LAYERS: Record<PackageKind, Place["layer"]> = { client: "client", docs: "tech_docs", code: "code" };

/** The first lines of a file an answer stands on, by the first footnote that leads there. */
function placeOfSource({ number, path, package: pkg, kind, lines }: AnswerSource, citations: Citation[]): Place | null {
  const first = citations.find((citation) => citation.number === number);
  if (path === null || first === undefined) return null;
  return {
    layer: KIND_LAYERS[kind ?? "docs"],
    package: pkg ?? "",
    path,
    line_from: lines[0]?.from ?? 1,
    line_to: lines[0]?.to ?? 1,
    ...(first.page === null ? {} : { page: first.page.page }),
    cited_text: first.cited_text,
    footnotes: [],
  };
}

/** The mismatches on an answer's lines: the first two, the rest behind «ещё N». */
function AnswerMismatches({ mismatches, actions }: { mismatches: Decided[]; actions: MismatchActions }) {
  const [all, setAll] = useState(false);
  const shown = all ? mismatches : mismatches.slice(0, SHOWN_MISMATCHES);
  return (
    <div className="chat-mismatches">
      {shown.map((decided, index) => (
        <ChatMismatch key={index} decided={decided} actions={actions} />
      ))}
      {shown.length < mismatches.length && (
        <button type="button" className="chat-prepared-button" onClick={() => setAll(true)}>
          ещё {mismatches.length - shown.length}
        </button>
      )}
    </div>
  );
}

function ChatMismatch({ decided, actions }: { decided: Decided; actions: MismatchActions }) {
  const { mismatch } = decided;
  return (
    <DecisionCard
      decided={decided}
      held={actions.held}
      onOpen={actions.onOpen}
      onDecide={(verdict: Verdict) => actions.onDecide({ mismatch, verdict })}
      onDiscuss={() => actions.onDiscuss({ kind: "mismatch", mismatch })}
    />
  );
}

/** What the field asks for: about what was taken last, or any question of the project. */
function questionHint(attached: Attachment[]): string {
  const last = attached[attached.length - 1];
  if (last === undefined) return "Вопрос о проекте";
  return last.kind === "step" ? "Что спросить об этом шаге?" : "Что спросить об этом несоответствии?";
}

function AnswerView({ answer, onOpen, actions }: { answer: ChatAnswer; onOpen: OpenCitation; actions: MismatchActions }) {
  const open = (citation: Citation) => onOpen(citation, answer.sources?.find(({ number }) => number === citation.number)?.path);
  const comparison = comparisonLine(answer.citations);
  const files = citedFiles(answer);
  return (
    <>
      {answer.knowledge_may_be_stale && (
        <p role="status" className="stale">
          {STALE_KNOWLEDGE}
        </p>
      )}
      {answer.not_kept !== undefined && (
        <p role="alert" className="error">
          {NOT_KEPT} Причина: {answer.not_kept}
        </p>
      )}
      {comparison && <p className="chat-compare">{comparison}</p>}
      <div className="chat-answer">
        <p className="chat-answer-text">
          <NotebookText text={answer.answer} citations={answer.citations} onOpen={open} />
        </p>
        {files.length > 0 && (
          <AnswerSources
            files={files}
            onOpenFile={(source) => {
              const place = placeOfSource(source, answer.citations);
              if (place !== null) actions.onOpen(place);
            }}
            onOpenQuote={open}
          />
        )}
      </div>
      {answer.mismatches !== undefined && answer.mismatches.length > 0 && <AnswerMismatches mismatches={answer.mismatches} actions={actions} />}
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
  actions,
  onOpenSummary,
}: {
  turn: Turn;
  selected: boolean;
  onSelect: () => void;
  onOpen: OpenCitation;
  actions: MismatchActions;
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
  if (turn.decision !== undefined) {
    const { mismatch, verdict, replaced } = turn.decision;
    return (
      <li className={`chat-turn${replaced ? " chat-turn--replaced" : ""}`}>
        <div className="chat-mine">
          <p className="chat-question">{turn.question}</p>
          {replaced && <p className="chat-asked-of">заменено</p>}
        </div>
        {!replaced && (
          <div className="chat-reply">
            <ChatMismatch decided={{ mismatch, verdict }} actions={actions} />
          </div>
        )}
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
        <AttachmentCards attached={turn.attached ?? NO_ATTACHED} />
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
        {turn.state === "answered" && <AnswerView answer={turn.answer} onOpen={onOpen} actions={actions} />}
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
  | { kind: "question"; question: string; attached: Attachment[]; answer: ChatAnswer }
  | { kind: "decision"; text: string; decision: Decision; replaced: boolean }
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
    if (remark.kind === "decision") {
      const { decision, text, replaced = false } = remark;
      return decision === undefined ? [] : [{ kind: "decision", text, decision, replaced }];
    }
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
        attached: remark.attached ?? NO_ATTACHED,
        answer: { answer: next.text, citations: next.citations, sources: next.sources, mismatches: next.mismatches },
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
  return turn.kind !== "question" || (turn.state === "answered" && turn.answer.not_kept === undefined);
}

/**
 * A folder's turns with its kept ones replaced by `kept`, which come first, and the question picked up by `picked`,
 * which comes last; this panel's own questions still waiting, left unanswered or answered and not written stay: the
 * discussion holds none of them. A turn read again in its place keeps its id, so what stands open in it stays, and so
 * does the answer selected.
 */
function withKept(turns: Turn[], folder: string, kept: Turn[], picked: Turn[]): Turn[] {
  const before = turns.filter((turn) => turn.project === folder && isKept(turn));
  const stays = turns.filter((turn) => turn.project !== folder || (!isKept(turn) && turn.pickedUp === undefined));
  const same = (turn: Turn, index: number) => before[index]?.kind === turn.kind && before[index].question === turn.question;
  return [...kept.map((turn, index) => (same(turn, index) ? { ...turn, id: before[index].id } : turn)), ...stays, ...picked];
}

/** What a question the app refused tells in the feed. */
function failedOutcome(failure: unknown): Outcome {
  return { state: "failed", message: errorMessage(failure), notSynced: isCommandError(failure, "not_synced") };
}

/**
 * The turn of a question this panel did not ask. None for one that is `inField` whole, or for one whose answer the
 * discussion holds already.
 */
function pickedTurns(id: number, project: string, asked: ChatQuestion | null, inField: boolean, discussion: Discussion, caption: string): Turn[] {
  if (asked === null || inField) return [];
  if (discussion.remarks.some((remark) => remark.kind === "question" && remark.at === asked.at)) return [];
  const { question, attached, at, error } = asked;
  const turn = { id, kind: "question" as const, project, question, attached, askedOf: caption, pickedUp: at };
  return [error === null ? { ...turn, state: "pending" } : { ...turn, ...failedOutcome(error) }];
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

function decisionTurn(id: number, project: string, text: string, decision: Turn["decision"], caption: string): Turn {
  return { id, kind: "decision", project, question: text, askedOf: caption, decision, state: "written" };
}

/** «Док» open at the choice of a document: the path it starts from and why the last try was refused. */
type Choosing = { path: string; failure: string | null };

/** The documents the chat's turns speak of, in the order they come up: quoted, decided on, attached or written. */
function mentionedIn(turns: Turn[]): string[] {
  const placed = (mismatches: Mismatch[]) => mismatches.flatMap((mismatch) => mismatch.places.map((place) => place.path));
  const paths = turns.flatMap((turn): (string | null)[] => {
    if (turn.kind === "document") return [turn.question];
    if (turn.decision !== undefined) return placed([turn.decision.mismatch]);
    const attached = (turn.attached ?? NO_ATTACHED).flatMap((one) => (one.kind === "mismatch" ? [one.mismatch] : []));
    if (turn.state !== "answered") return placed(attached);
    const { sources = NO_SOURCES, mismatches = [] } = turn.answer;
    return [...placed(attached), ...sources.map((source) => source.path), ...placed(mismatches.map(({ mismatch }) => mismatch))];
  });
  return [...new Set(paths.filter((path): path is string => path !== null))];
}

/** A draft the app is writing for the project that this panel did not ask for: another chat or window did. */
type PickedUp = { stage: CreationStage };

/**
 * One chat of the project's discussion with its notebook. The window opens it anew for each chat (its `key`), so `chat`
 * never changes under a mounted panel. The selected answer — the last one until a click picks another — reports its
 * sources through `onSourcesChange` (null while there is no answer); `onChatChanged` hears, with the chat's id and whether this panel is still open, of every remark kept
 * in it, which may rename or reorder it in the list; `reread` counts the window's requests to read the chat again, such
 * as when an answer came for it while another panel was open.
 * `blocked` holds asking while the provider choice is still being saved, `notebookBusy` holds it, drafting and edits
 * while the project's summary or analysis runs; `onAsking` hears whether a question waits, which holds those in turn. A `notebookConsent` not given holds drafting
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
  notebookConsent = "given",
  editModelConsent = "given",
  onAskEditModelConsent,
  onDocumentWritten,
  onSourcesChange,
  onChatChanged,
  reread = 0,
  onActions,
  onCreated,
  onAsking,
  onOpenSummary,
  onLoginRequired,
  loginRestored = 0,
  attach,
}: {
  root: string;
  chat: string;
  provider: Provider | null;
  blocked?: boolean;
  notebookBusy?: boolean;
  notebookConsent?: NotebookConsent;
  editModelConsent?: EditModelConsent;
  onAskEditModelConsent?: () => Promise<boolean>;
  onDocumentWritten?: () => void;
  onSourcesChange?: (sources: AnswerSource[] | null) => void;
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
  attach?: AttachRequest;
}) {
  const consentMissing = notebookConsent === "missing";
  const editModelConsentMissing = editModelConsent === "missing";
  const [question, setQuestion] = useState("");
  const [attached, setAttached] = useState<Attachment[]>(NO_ATTACHED);
  const attachId = attach?.id;
  const attachNow = useRef((_attachment: Attachment) => {});
  /** The same thing is attached once, however many times «Обсудить» is pressed. */
  attachNow.current = (attachment) => {
    setAttached((now) => (now.some((one) => JSON.stringify(one) === JSON.stringify(attachment)) ? now : [...now, attachment]));
    document.getElementById("chat-question")?.focus();
  };
  useEffect(() => {
    if (attach !== undefined) attachNow.current(attach.attachment);
  }, [attachId]);
  /** The question refused for the login and the `loginRestored` it met: sent again once a later login is made. */
  const waitingForLogin = useRef<{ asked: string; attached: Attachment[]; since: number } | null>(null);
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
  const { open: openWindow, fileWindow } = useFileWindow();
  const [discussionError, setDiscussionError] = useState<string | null>(null);
  const [selectedId, setSelectedId] = useState<number | null>(null);
  const [choosing, setChoosing] = useState<Choosing | null>(null);
  /** The path the notebook drafts now, and whether «Док» was closed meanwhile: the work goes on without it. */
  const [draftedPath, setDraftedPath] = useState("");
  const [draftHidden, setDraftHidden] = useState(false);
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
  const draftHiddenNow = useRef(false);
  /** The path «Док» starts from next: of a draft sent back for rework, or of one stopped. */
  const nextPath = useRef("");
  const lastId = useRef(0);
  /** Drafts this panel started, so the app's answer of what runs is not taken for another's. */
  const draftStarts = useRef(0);
  const scroller = useRef<HTMLDivElement>(null);
  /** The next change of the turns leaves the chat scrolled where it is: the person is at a card in the middle of it. */
  const staysPut = useRef(false);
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
  /** The folders this panel asked a question in: it hears of that question from its own command, not from the app. */
  const askedIn = useRef(new Set<string>());
  /**
   * Where the refused question picked up last went, settled once: reading the chat again neither gives it to the field
   * twice nor moves it there from the chat once the field is free.
   */
  const settledRefusal = useRef<{ at: string; inField: boolean } | null>(null);
  const questionNow = useRef(question);
  questionNow.current = question;
  const attachedNow = useRef(attached);
  attachedNow.current = attached;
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
    !notebookBusy &&
    !blocked &&
    project !== "" &&
    notebookConsent === "given" &&
    !draftingAnywhere &&
    choosing === null &&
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
  runs.current = { doc: openDoc, again: () => (nextPath.current !== "" ? void draftAt(nextPath.current) : openDoc()) };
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
    !notebookBusy &&
    !blocked &&
    project !== "" &&
    discussed &&
    (editModelConsent === "given" || editModelConsent === "unasked") &&
    !editing &&
    !draftingAnywhere &&
    choosing === null &&
    shownDraft === null;
  /** An empty chat starts from chips; once anything is in it, «Внести договорённости в проект» takes their place. */
  const read = readFor === `${project}\n${chat}`;
  const starting = project !== "" && read && !discussed;
  const canProposeTask =
    !waiting &&
    !notebookBusy &&
    !blocked &&
    starting &&
    (editModelConsent === "given" || editModelConsent === "unasked") &&
    !editing &&
    !draftingAnywhere &&
    choosing === null &&
    shownDraft === null;

  useEffect(() => {
    setChoosing(null);
    setShownDraft(null);
    setShownEdits(null);
    setEditsFailure(null);
    nextPath.current = "";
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

  const choosingNow = useRef(choosing);
  choosingNow.current = choosing;

  /**
   * Opens «Док» with why the chat's last draft failed, as the panel that waited for it would have. Asked only once no
   * draft runs: kept while it still counted as running, a failure asked for beside that would be missed.
   */
  function showKeptFailure(folder: string, kept: string) {
    const startsAtAsk = draftStarts.current;
    creationsRunning(folder)
      .then(async (kinds) => {
        if (kinds.includes("draft")) return;
        const failed = await draftFailure(folder, kept);
        if (failed === null || draftStarts.current !== startsAtAsk || choosingNow.current !== null) return;
        if (shownProject.current !== folder || shownChat.current !== kept) return;
        nextPath.current = failed.path;
        setChoosing({ path: failed.path, failure: errorMessage(failed.error) });
        listDraftable();
      })
      .catch(() => {});
  }

  useEffect(() => {
    if (project !== "") showKeptFailure(project, chat);
  }, [project, chat, provider]);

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
            showKeptFailure(project, chat);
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
    /* The question first: answered between the two reads, it is in the discussion, never in neither. */
    const readBoth = async () => {
      const asked = await chatQuestion(project, chat).catch(() => null);
      return { asked, discussion: await readDiscussion(project, chat) };
    };
    readBoth()
      .then(({ asked, discussion }) => {
        if (cancelled) return;
        if ((answeredIn.current[project] ?? 0) !== answeredBefore) {
          setRereads((count) => count + 1);
          return;
        }
        const waitsHere =
          taskRuns.current.has(project) ||
          turnsNow.current.some((turn) => turn.project === project && turn.state === "pending" && turn.pickedUp === undefined);
        if (waitsHere) {
          deferredReads.current.add(project);
          return;
        }
        const kept: Turn[] = keptRemarks(discussion).map((remark): Turn => {
          if (remark.kind === "document") return documentTurn(++lastId.current, project, remark.path, caption);
          if (remark.kind === "edits") return editsTurn(++lastId.current, project, remark.summary, caption);
          if (remark.kind === "task") return taskTurn(++lastId.current, project, remark.text);
          if (remark.kind === "decision") {
            const { text, decision, replaced } = remark;
            return decisionTurn(++lastId.current, project, text, { ...decision, replaced }, caption);
          }
          if (remark.kind === "summary") return summaryTurn(++lastId.current, project, remark.summary, caption);
          return {
            id: ++lastId.current,
            kind: "question",
            project,
            question: remark.question,
            attached: remark.attached,
            askedOf: caption,
            state: "answered",
            answer: remark.answer,
          };
        });
        const elsewhere = askedIn.current.has(project) ? null : asked;
        const before = turnsNow.current.find((turn) => turn.project === project && turn.pickedUp === elsewhere?.at);
        const inField = elsewhere !== null && giveBackPickedUp(elsewhere);
        const picked = pickedTurns(before?.id ?? ++lastId.current, project, elsewhere, inField, discussion, caption);
        setTurns((current) => withKept(current, project, kept, picked));
        setReadFor(`${project}\n${chat}`);
      })
      .catch((failure) => {
        if (cancelled) return;
        setTurns((current) => withKept(current, project, [], []));
        setReadFor(`${project}\n${chat}`);
        if (!isCommandError(failure, "root_not_found")) setDiscussionError(errorMessage(failure));
      });
    return () => {
      cancelled = true;
    };
  }, [project, chat, provider, rereads, reread]);

  useEffect(() => {
    const history = scroller.current;
    if (history && !staysPut.current) history.scrollTop = history.scrollHeight;
    staysPut.current = false;
  }, [turns]);

  /** What was just taken to discuss stands at the end of the chat: it is brought into view. */
  useEffect(() => {
    const history = scroller.current;
    if (history && attached.length > 0) history.scrollTop = history.scrollHeight;
  }, [attached.length]);

  /**
   * A question this panel did not ask that was refused for the login or for its length goes back to the field, once.
   * Tells whether it stands there instead of in the chat: only one refused for the login, and only whole, so with
   * nothing typed and nothing else attached. Otherwise the chat keeps it, or it would be seen nowhere.
   */
  function giveBackPickedUp({ question: asked, attached: attachedTo, at, error }: ChatQuestion): boolean {
    if (error === null) return false;
    const login = isCommandError(error, "login_required");
    if (!login && !isCommandError(error, "refused")) return false;
    if (settledRefusal.current?.at === at) return settledRefusal.current.inField;
    const free =
      questionNow.current === "" &&
      (attachedNow.current.length === 0 || JSON.stringify(attachedNow.current) === JSON.stringify(attachedTo));
    const inField = login && free;
    settledRefusal.current = { at, inField };
    if (inField || !login) giveBack(asked, attachedTo);
    return inField;
  }

  /**
   * Follows the question picked up, each second, until it stops waiting; the chat is then read again, which brings the
   * answer or the refusal. A login it was refused for is asked for only here, as it comes: one told at the opening of
   * the panel may be long made.
   */
  const followed = shownTurns.find((turn) => turn.pickedUp !== undefined && turn.state === "pending")?.pickedUp;
  useEffect(() => {
    if (followed === undefined) return;
    let stopped = false;
    let poll: ReturnType<typeof setTimeout> | undefined;
    function look() {
      poll = setTimeout(() => {
        chatQuestion(project, chat)
          .then((now) => {
            if (stopped) return;
            if (now?.at === followed && now?.error === null) return look();
            if (now === null) onChatChanged?.(chat, alive.current);
            else if (now.error !== null && isCommandError(now.error, "login_required")) onLoginRequired?.();
            setRereads((count) => count + 1);
          })
          .catch(() => {
            if (!stopped) look();
          });
      }, STEP_POLL_MS);
    }
    look();
    return () => {
      stopped = true;
      clearTimeout(poll);
    };
  }, [followed, project]);

  function settle(id: number, outcome: Outcome) {
    setTurns((current) => current.map((turn) => (turn.id === id ? { ...turn, ...outcome } : turn)));
  }

  /**
   * Adds the question as a pending turn and settles it with what `run` brings. One refused for the login leaves no turn:
   * it waits in the box for the login over the window and goes again as a new one.
   */
  async function start(shown: string, attached: Attachment[], run: () => Promise<Outcome>) {
    const id = ++lastId.current;
    setEditsFailure(null);
    askedIn.current.add(project);
    setTurns((current) => [
      /* A refusal picked up is forgotten once the next question starts. */
      ...current.filter((turn) => turn.project !== project || turn.pickedUp === undefined),
      { id, kind: "question", project, question: shown, attached, askedOf: askedOf(project, provider), state: "pending" },
    ]);
    try {
      settle(id, await run());
    } catch (failure) {
      if (isCommandError(failure, "login_required") || isCommandError(failure, "cancelled")) {
        setTurns((current) => current.filter((turn) => turn.id !== id));
        return;
      }
      settle(id, failedOutcome(failure));
    }
  }

  async function handleSubmit(event: FormEvent) {
    event.preventDefault();
    const asked = question.trim();
    if (asked === "" || !canAsk) return;
    if (waitingForLogin.current?.asked === asked) waitingForLogin.current = null;
    setQuestion("");
    setAttached(NO_ATTACHED);
    await askQuestion(asked, attached);
  }

  /** Gives a refused question back to the field with what was attached, unless another is there already. */
  function giveBack(asked: string, attachedTo: Attachment[]) {
    setQuestion((typed) => (typed === "" ? asked : typed));
    setAttached((now) => (now.length === 0 ? attachedTo : now));
  }

  /** Asks the notebook `asked`, typed in the field with `attachedTo` or offered on a chip of an empty chat. */
  async function askQuestion(asked: string, attachedTo: Attachment[] = NO_ATTACHED) {
    if (!canAsk) return;
    const askedFor = project;
    await start(asked, attachedTo, async () => {
      try {
        const answer = await askInDiscussion(askedFor, chat, asked, attachedTo);
        answeredIn.current[askedFor] = (answeredIn.current[askedFor] ?? 0) + 1;
        setSelectedId(null);
        if (answer.not_kept === undefined) onChatChanged?.(chat, alive.current);
        return { state: "answered", answer };
      } catch (failure) {
        const loginRequired = isCommandError(failure, "login_required");
        if ((loginRequired || isCommandError(failure, "refused")) && shownProject.current === askedFor) {
          giveBack(asked, attachedTo);
        }
        if (loginRequired) {
          waitingForLogin.current = { asked, attached: attachedTo, since: loginRestoredNow.current };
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
      giveBack(refused.asked, refused.attached);
      return;
    }
    waitingForLogin.current = null;
    /* The question still in the field goes as it stands there now; one replaced goes as it was, and takes its own. */
    const inField = question === refused.asked;
    if (inField) setQuestion("");
    if (inField || attached === refused.attached) setAttached(NO_ATTACHED);
    void askQuestion(refused.asked, inField ? attached : refused.attached);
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

  /** Opens «Док» at the choice of a document. */
  function openDoc() {
    if (!canDraft) return;
    setChoosing({ path: nextPath.current, failure: null });
    listDraftable();
  }

  /** Read anew each time «Док» opens, so a file written since is offered too. */
  function listDraftable() {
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

  /** What the window tells of a stopped draft; starting again clears it and drafts the same document. */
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

  /**
   * Drafts the document at `path`, chosen in «Док» or tried before. A refusal brings «Док» back to the choice with the
   * reason, even when it was closed meanwhile; a stop only when it is open. A draft that comes for a folder no longer
   * shown is dropped.
   */
  async function draftAt(path: string) {
    if (drafting) return;
    const draftedFor = project;
    draftStarts.current += 1;
    nextPath.current = path;
    setNotice(null);
    setChoosing(null);
    setDrafting(true);
    setDraftedPath(path);
    setDraftHidden(false);
    draftHiddenNow.current = false;
    setDraftStartedAt(Date.now());
    setDraftWait(DRAFT_WAIT);
    setDraftStage("sending");
    const stopWatching = watchDiscussionStep(draftedFor, (step) => {
      setDraftWait(draftWaitAt(step));
      setDraftStage((current) => discussionStage(step, current));
    });
    const chooseAgain = (failure: string | null) => {
      setChoosing({ path, failure });
      listDraftable();
    };
    try {
      const draft = await draftDocument(draftedFor, chat, path);
      if (shownProject.current === draftedFor) setShownDraft({ draft, writing: false, failure: null });
    } catch (failure) {
      if (isCommandError(failure, "cancelled")) {
        setNotice(stoppedNotice(errorMessage(failure)));
        if (!draftHiddenNow.current && shownProject.current === draftedFor) chooseAgain(null);
      } else if (shownProject.current === draftedFor) {
        chooseAgain(errorMessage(failure));
      }
    } finally {
      stopWatching();
      setDrafting(false);
    }
  }

  function closeDoc() {
    if (shownDraft !== null) closeDraft(false);
    else if (drafting) {
      draftHiddenNow.current = true;
      setDraftHidden(true);
    } else {
      if (choosing?.failure) void forgetDraft(project, chat).catch(() => {});
      setChoosing(null);
    }
  }

  const docStep: DocStep | null =
    shownDraft !== null
      ? { state: "draft", ...shownDraft, onWrite: () => void writeShownDraft(), onRework: () => closeDraft(true) }
      : drafting
        ? draftHidden
          ? null
          : { state: "drafting", path: draftedPath, wait: draftWait, onStop: () => stopNow.current() }
        : choosing !== null
          ? { state: "choosing", ...choosing }
          : null;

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
      nextPath.current = "";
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
    nextPath.current = rework ? shownDraft.draft.path : "";
    setShownDraft(null);
    void forgetDraft(project, chat).catch(() => {});
  }

  /**
   * Proposes edits from the task typed on the chip of an empty chat. The task shows in the chat at once, as the app
   * keeps it; a refusal before it was kept (consent, a run going on) is set right by reading the chat again. A run that
   * failed or was stopped after that leaves the task in the chat, which takes its name from it.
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
      onChatChanged?.(proposedIn, alive.current);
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

  function openCited({ package: pkg, cited_text: cited, page }: Citation, path?: string | null) {
    if (pkg !== null) openWindow({ title: pkg, cited, root: project, read: () => openCitation(project, pkg, cited, path, page?.page) });
  }

  function openQuoted(place: Place) {
    openWindow({ title: place.path, cited: place.cited_text, root: project, read: () => openPlace(project, place) });
  }

  /** Kept in the chat, it is read again: the word shows as a remark and on every card of the same mismatch. */
  async function decide(decision: Decision) {
    const decidedIn = project;
    await keepDecisions(decidedIn, chat, [decision]);
    answeredIn.current[decidedIn] = (answeredIn.current[decidedIn] ?? 0) + 1;
    onChatChanged?.(chat, alive.current);
    staysPut.current = true;
    setRereads((count) => count + 1);
  }

  const mismatchActions: MismatchActions = {
    held: waiting,
    onOpen: openQuoted,
    onDecide: decide,
    onDiscuss: (attachment) => attachNow.current(attachment),
  };

  const draft = (
    <>
      <button
        type="button"
        className="chat-prepared-button"
        disabled={!canDraft}
        aria-describedby={draftDescription}
        onClick={openDoc}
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
          discussionError === null &&
          attached.length === 0 && (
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
                actions={mismatchActions}
                onOpenSummary={onOpenSummary}
              />
            ))}
          </ol>
        )}
        <AttachmentCards attached={attached} onRemove={(index) => setAttached((now) => now.filter((_, at) => at !== index))} />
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
      <form className="chat-form" onSubmit={handleSubmit}>
        <label htmlFor="chat-question" className="visually-hidden">
          Вопрос
        </label>
        <div className="row">
          <input
            id="chat-question"
            value={question}
            onChange={(event) => setQuestion(event.currentTarget.value)}
            placeholder={questionHint(attached)}
          />
          <button type="submit" disabled={!canAsk || question.trim() === ""} title={notebookBusy ? NOTEBOOK_BUSY : undefined}>
            Спросить
          </button>
        </div>
      </form>
      {fileWindow}
      {docStep && (
        <DocWindow step={docStep} draftable={draftable} mentioned={mentionedIn(shownTurns)} onDraft={(path) => void draftAt(path)} onClose={closeDoc} />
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
