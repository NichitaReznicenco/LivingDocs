import { FormEvent, Fragment, KeyboardEvent, ReactNode, Ref, useEffect, useMemo, useRef, useState } from "react";

import {
  AnswerSource,
  ChatAnswer,
  Citation,
  CitedReport,
  CommandError,
  CreationStage,
  Discussion,
  PackageKind,
  PairReport,
  Place,
  SavedReport,
  Provider,
  analysisState,
  analyzeProject,
  askInDiscussion,
  cancelCreation,
  cancelEdits,
  CreationKind,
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
  latestReport,
  openCitation,
  openCreated,
  openReportCitation,
  proposeEdits,
  proposeTaskEdits,
  readDiscussion,
  SourceKind,
  summarizeProject,
  writeDraft,
  writeEdits,
} from "./api";
import { DocumentModal, Opened } from "./DocumentModal";
import { DraftModal, ShownDraft } from "./DraftModal";
import { formatElapsed, useElapsedSeconds } from "./elapsed";
import { EditsModal } from "./EditsModal";
import { ActionSet, CANCELLED_TEXT, Creating, NO_ACTIONS, NOTICE_MS, StopNotice, discussionStage } from "./feedActions";
import {
  KIND_NAMES,
  LAYER_MISSING,
  LAYER_NAMES,
  MISMATCH_KIND_NAMES,
  SOURCE_NAMES,
  UNKNOWN_MISMATCH_KIND,
} from "./kinds";

type Outcome =
  | { state: "answered"; answer: ChatAnswer; warnings?: string[]; file?: string; fileDeleted?: boolean }
  | { state: "reported"; saved: SavedReport }
  | { state: "written" }
  | { state: "failed"; message: string; notSynced: boolean };

/**
 * `wait` is what the reply says while it is pending; `project` is the folder it was asked of. A document turn is the
 * mark of a document written from the discussion, its path in `question`; an edits turn is the outcome of writing
 * edits, its line in `question`; a summary turn asks «Сводка».
 */
/**
 * The edit model's consent as the window knows it: `unknown` while it is read or could not be, which holds
 * «Внести договорённости в проект» without claiming a refusal; `unasked` lets the button ask for it first.
 * The fake model needs none, so it is `given`.
 */
/** A request to bring a summary's reply to view; `id` tells a repeated request for the same file from the one shown. */
export type HighlightRequest = { file: string; id: number };

/** Text to put into the question, unsent, as the comparison's «Обсудить в чате» asks; `id` tells a repeated request. */
export type PrefillRequest = { text: string; id: number };

export type EditModelConsent = "given" | "missing" | "unknown" | "unasked";

type Turn = {
  id: number;
  kind: "question" | "summary" | "analysis" | "document" | "edits" | "task";
  project: string;
  question: string;
  askedOf: string;
  wait: string;
} & (
  | { state: "pending"; startedAt: number; stage: CreationStage }
  | Outcome
);

type PendingTurn = Turn & { state: "pending" };

const PROVIDER_NAMES: Record<Provider, string> = {
  fake: "Фейковый",
  notebooklm: "Gemini Notebook",
};

const ANALYSIS_LABEL = "Найти несоответствия";
const UNBOUND_SOURCE = "Сноска не привязана к файлу";
const NO_SOURCES: AnswerSource[] = [];
const STALE_KNOWLEDGE = "Знания могли устареть: последняя синхронизация проекта не удалась.";
const QUESTION_WAIT = "Блокнот думает…";
const SUMMARY_LABEL = "Сводка";
const SUMMARY_WAIT = "Блокнот составляет сводку…";
const MATERIALS_WAIT = "Готовлю материалы для блокнота…";
const SUMMARY_NO_CONSENT_ID = "summary-no-consent";
const ANALYSIS_COST_ID = "analysis-cost";
const ANALYSIS_NO_CONSENT_ID = "analysis-no-consent";
const DRAFT_LABEL = "Оформить документ";
const DRAFT_NO_CONSENT_ID = "draft-no-consent";
const DRAFT_EMPTY_ID = "draft-empty";
const ANALYSIS_SLOT_LABEL = "Сверка";
const DRAFT_SLOT_LABEL = "Документ";
const DRAFT_CAPTION = "Док";
const ANALYSIS_COST_TEXT = "3 вопроса блокноту";
const ANALYSIS_NO_CONSENT_TEXT = "Анализ недоступен: отправка в Gemini Notebook не разрешена для этого проекта.";
const SUMMARY_NO_CONSENT_TEXT = "Сводка недоступна: отправка в Gemini Notebook не разрешена для этого проекта.";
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
const SHORT_SHA_CHARS = 7;
/** Worded as the commit label of a package built from uncommitted edits. */
const UNCOMMITTED_MARK = " + незакоммиченные правки";
/** "2026-11-16T18:34:00+02:00" → "2026-11-16 18:34" */
const MINUTE_PRECISION_CHARS = 16;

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

/** Whose word a citation is: a package's kind, the mismatch report, or null for a source outside the project. */
function citedKind(citation: Citation): SourceKind | null {
  return citation.report ? "report" : citation.kind;
}

function Footnote({ citation, onOpen }: { citation: Citation; onOpen: OpenCitation }) {
  const kind = citedKind(citation);
  if (kind === null) return <span className="footnote footnote--outside">[{citation.number}]</span>;
  return (
    <button
      type="button"
      className={`footnote footnote--${kind}`}
      aria-label={`Сноска ${citation.number}: ${SOURCE_NAMES[kind]}`}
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

/** "docs/mismatches/2026-11-08-0346.md:9-10", or the report's path alone when it no longer holds the quote. */
function reportPlace(report: CitedReport): string {
  return report.lines === null ? report.path : `${report.path}:${report.lines.from}-${report.lines.to}`;
}

/**
 * The package a citation comes from, "2026-11-11-brief.pdf, стр. 2" for a page of a client PDF, or the place in the
 * mismatch report.
 */
function citedSource(citation: Citation): string | null {
  if (citation.report) return reportPlace(citation.report);
  if (citation.page === null) return citation.package;
  const fileName = citation.page.path.slice(citation.page.path.lastIndexOf("/") + 1);
  return `${fileName}, стр. ${citation.page.page}`;
}

/**
 * "[1] Архитектурные решения · коммит abc1234 · 2026-11-09 10:00 +02:00", or "[2] docs/mismatches/….md:9-10" for the
 * mismatch report, which has no build.
 */
function citationLabel(citation: Citation): string {
  if (citation.report) {
    const exact = citation.report.lines === null ? " — без точных строк" : "";
    return `[${citation.number}] ${reportPlace(citation.report)}${exact}`;
  }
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
            const kind = citedKind(citation);
            return (
              <li key={`${citation.number}-${index}`} className={`citation citation--${kind ?? "outside"}`}>
                {kind && <span className={`kind-badge kind-badge--${kind}`}>{SOURCE_NAMES[kind]}</span>}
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

type OpenSource = (pkg: string, cited: string) => void;

/** `path:from-to`, or `path, стр. N` in a PDF. */
function placeLabel(place: Place): string {
  if (place.page !== undefined) return `${place.path}, стр. ${place.page}`;
  return `${place.path}:${place.line_from}-${place.line_to}`;
}

/** `[2, 5] ` for the footnotes that led to a place; nothing for a report saved without them. */
function footnoteMarks(place: Place): string {
  return place.footnotes.length === 0 ? "" : `[${place.footnotes.join(", ")}] `;
}

function pairLayers(pair: PairReport): string {
  return `${LAYER_NAMES[pair.left]} ↔ ${LAYER_NAMES[pair.right]}`;
}

function PairView({ pair, onOpen }: { pair: PairReport; onOpen: OpenSource }) {
  const layers = pairLayers(pair);
  return (
    <section aria-label={layers} className="report-pair">
      <h3>{layers}</h3>
      {pair.state === "no_mismatches" && <p className="report-note">несоответствий нет</p>}
      {pair.state === "not_checked" && <p className="report-note">не проверена: {LAYER_MISSING[pair.missing]}</p>}
      {pair.state === "package_failed" && (
        <p className="report-note">
          не проверена: пакет «{pair.package}» не собран — {pair.reason}
        </p>
      )}
      {pair.state === "checked" && (
        <ol className="report-items">
          {pair.items.map((item) => (
            <li key={item.number} className="report-item">
              <p className="report-item-head">
                <span className={`mismatch-kind mismatch-kind--${item.kind ?? "unknown"}`}>
                  {item.kind === null ? UNKNOWN_MISMATCH_KIND : MISMATCH_KIND_NAMES[item.kind]}
                </span>
                <span className="report-layers">{layers}</span>
              </p>
              <p className="report-text">
                <NotebookText text={item.text} />
              </p>
              {item.places.length === 0 ? (
                <p className="report-note">без точных строк</p>
              ) : (
                <p className="report-places">
                  {item.places.map((place) => (
                    <button
                      key={`${place.path}|${place.page ?? ""}|${place.line_from}-${place.line_to}`}
                      type="button"
                      className={`report-place report-place--${place.layer}`}
                      title={`${LAYER_NAMES[place.layer]} — открыть`}
                      onClick={() => onOpen(place.package, place.cited_text)}
                    >
                      {footnoteMarks(place)}
                      {placeLabel(place)}
                    </button>
                  ))}
                </p>
              )}
            </li>
          ))}
        </ol>
      )}
    </section>
  );
}

/**
 * The mismatch report as a card of the chat: when and on which commit it ran, the file it is saved in, then every
 * pair of layers.
 */
function ReportCard({ saved, onOpen }: { saved: SavedReport; onOpen: OpenSource }) {
  const report = saved.report;
  const edits = report.uncommitted ? UNCOMMITTED_MARK : "";
  const commit = report.commit === null ? "вне git" : `коммит ${report.commit.slice(0, SHORT_SHA_CHARS)}${edits}`;
  const started = report.started_at.slice(0, MINUTE_PRECISION_CHARS).replace("T", " ");
  return (
    <section aria-label="Отчёт о несоответствиях" className="report">
      <p className="report-head">
        Отчёт о несоответствиях · {started} · {commit} · <code>{saved.path}</code>
      </p>
      {report.warnings && report.warnings.length > 0 && (
        <section aria-label="Предупреждения синхронизации" className="report-pair">
          <h3>Предупреждения синхронизации</h3>
          <ul className="report-warnings">
            {report.warnings.map((warning) => (
              <li key={`${warning.package}: ${warning.text}`} className="report-note">
                «{warning.package}»: {warning.text}
              </li>
            ))}
          </ul>
        </section>
      )}
      {report.pairs.map((pair) => (
        <PairView key={pairLayers(pair)} pair={pair} onOpen={onOpen} />
      ))}
    </section>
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
  onOpenSource,
  onShowFile,
  onOpenSummary,
  highlighted = false,
  highlightRef,
}: {
  turn: Turn;
  selected: boolean;
  onSelect: () => void;
  onOpen: OpenCitation;
  onOpenSource: OpenSource;
  onShowFile?: (path: string) => void;
  onOpenSummary?: (file: string) => void;
  highlighted?: boolean;
  highlightRef?: Ref<HTMLLIElement>;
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
    <li className={`chat-turn${highlighted ? " chat-turn--highlighted" : ""}`} ref={highlighted ? highlightRef : undefined}>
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
            {turn.wait}
          </p>
        )}
        {turn.state === "answered" &&
          turn.warnings?.map((warning) => (
            <p key={warning} role="status" className="stale">
              {warning}
            </p>
          ))}
        {turn.state === "answered" && <AnswerView answer={turn.answer} onOpen={onOpen} onShowFile={onShowFile} />}
        {turn.kind === "summary" && turn.state === "answered" && turn.fileDeleted === true && (
          <p className="chat-hint">файл удалён</p>
        )}
        {turn.kind === "summary" && turn.state === "answered" && turn.file !== undefined && turn.fileDeleted !== true && (
          <p className="chat-saved">
            Сохранено:{" "}
            <button type="button" className="citation-open" onClick={() => onOpenSummary?.(turn.file!)}>
              {turn.file}
            </button>
          </p>
        )}
        {turn.state === "reported" && <ReportCard saved={turn.saved} onOpen={onOpenSource} />}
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
  | { kind: "summary"; answer: ChatAnswer; file?: string; fileDeleted?: boolean }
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
          answer: { answer: remark.text, citations: remark.citations },
          file: remark.file,
          fileDeleted: remark.file_deleted === true,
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

/** An answered question: the answers whose sources the tree can show; a summary stands on none. */
function isSelectable(turn: Turn): turn is Turn & { kind: "question"; state: "answered" } {
  return turn.kind === "question" && turn.state === "answered";
}

/** A question or a summary: what the notebook answers into the discussion. */
function asksNotebook(turn: Turn): boolean {
  return turn.kind === "question" || turn.kind === "summary";
}

/** Whether the discussion keeps the turn, so that reading it again brings the turn back. */
function isKept(turn: Turn): boolean {
  return (
    turn.kind === "document" ||
    turn.kind === "edits" ||
    turn.kind === "task" ||
    (asksNotebook(turn) && turn.state === "answered")
  );
}

/**
 * A folder's turns with its kept ones replaced by `kept`, which come first; its analyses and the questions still
 * waiting or left unanswered stay: the discussion holds none of them.
 */
function withKept(turns: Turn[], folder: string, kept: Turn[]): Turn[] {
  const stays = turns.filter((turn) => turn.project !== folder || !isKept(turn));
  return [...kept, ...stays];
}

function documentTurn(id: number, project: string, path: string, caption: string): Turn {
  return { id, kind: "document", project, question: path, askedOf: caption, wait: "", state: "written" };
}

function editsTurn(id: number, project: string, summary: string, caption: string): Turn {
  return { id, kind: "edits", project, question: summary, askedOf: caption, wait: "", state: "written" };
}

function taskTurn(id: number, project: string, task: string): Turn {
  return { id, kind: "task", project, question: task, askedOf: TASK_CAPTION, wait: "", state: "written" };
}

/** The path being typed or picked for a document, and why the last try was refused. */
type DraftForm = { path: string; failure: string | null };

/** The project's documents a draft may rewrite, offered in the form beside a new path. */
type Draftable = { state: "loading" } | { state: "listed"; paths: string[] } | { state: "failed"; message: string };

type Latest = { state: "none" } | { state: "shown"; saved: SavedReport } | { state: "failed"; message: string };

/**
 * A running analysis: its step as the app words it, null until the first poll answers, its stage, whether it was
 * found running rather than started here, and when it was started here (null when found running).
 */
type RunningAnalysis = { step: string | null; stage: CreationStage; resumed: boolean; startedAt: number | null };
/** A summary or draft the app is making for the project that this panel did not ask for: another chat or window did. */
type PickedUp = { kind: "summary" | "draft"; stage: CreationStage };
const ACTION_OF = { summary: "sum", draft: "doc" } as const;

/** Running analyses by the folder they run for, so a refused try in one folder leaves another's alone. */
type RunningByFolder = Record<string, RunningAnalysis>;

function without(running: RunningByFolder, folder: string): RunningByFolder {
  if (!(folder in running)) return running;
  const rest = { ...running };
  delete rest[folder];
  return rest;
}

/**
 * One chat of the project's discussion with its notebook, and the mismatch analysis. The window opens it anew for
 * each chat (its `key`), so `chat` never changes under a mounted panel. The chat, the latest saved report and
 * a running or failed analysis are asked of the app on opening the project and shown for that project only; an
 * analysis card started here lives as long as the panel. The selected answer — the last one until a click picks
 * another — reports its sources through `onSourcesChange` (null while there is no answer); a click on a source's chip
 * asks `onShowFile` to show its file; `onChatChanged` hears, with the chat's id and whether this panel is still open, of every remark kept in it, which
 * may rename or reorder it in the list; `reread` counts the window's requests to read the chat again, such as when an
 * answer came for it while another panel was open.
 * `blocked` holds asking while the provider choice is still being saved; `syncing` and `consentMissing` hold
 * the analysis, which syncs the project first. `consentMissing` holds the summary too, which sends the latest report,
 * and drafting a document, which sends the discussion and the project's quotes; `onDocumentWritten` hears of every
 * document written into the project. `syncing` is the knowledge being updated: a question still goes, the app waits
 * for the sync itself. With the edit model's consent `unasked`, «Внести договорённости в проект» first awaits
 * `onAskEditModelConsent` and runs only on a yes.
 * With `onActions`, the summary, the analysis (named «Сверка») and the document («Документ») are not drawn here: the
 * window hears them as actions of the feed's row, with what the chat is creating now, and starts them through their
 * `run`. `onCreated` hears of every summary, analysis and document that was made.
 */
export function ChatPanel({
  root,
  chat,
  provider,
  blocked = false,
  syncing = false,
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
  onLoginRequired,
  loginRestored = 0,
  highlight,
  prefill,
}: {
  root: string;
  chat: string;
  provider: Provider | null;
  blocked?: boolean;
  syncing?: boolean;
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
  /** A question met an expired login the app could not repair: the window asks the person to log in. */
  onLoginRequired?: () => void;
  /** Grows with each login made over the window; a question waiting for it then goes again. */
  loginRestored?: number;
  /**
   * A summary to bring to the middle of the chat and light, by its file, as the feed's «Открыть чат» asks; `id` tells
   * a repeated request from the one already shown.
   */
  highlight?: HighlightRequest;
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
  const [latest, setLatest] = useState<Latest>({ state: "none" });
  const [running, setRunning] = useState<RunningByFolder>({});
  const [stopped, setStopped] = useState<CommandError | null>(null);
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
  /** The summary, draft or analysis the person stopped; the window tells it for `NOTICE_MS`. */
  const [notice, setNotice] = useState<StopNotice | null>(null);
  const [pickedUp, setPickedUp] = useState<PickedUp | null>(null);
  const pickedUpKind = pickedUp?.kind ?? null;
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
  const analysisStarts = useRef(0);
  /** Summaries and drafts this panel started, so the app's answer of what runs is not taken for another's. */
  const discussionStarts = useRef(0);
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
  /** A picked-up summary holds what the panel's own waiting summary holds; a picked-up draft what its own draft holds. */
  const waiting = shownTurns.some((turn) => turn.state === "pending") || pickedUp?.kind === "summary";
  const draftingAnywhere = drafting || pickedUp?.kind === "draft";
  /** What the panel itself is making now, so the app's answer of what runs is not picked up as another's. */
  const ownDiscussion = useRef({ summary: false, draft: false });
  ownDiscussion.current = { summary: shownTurns.some((turn) => turn.kind === "summary" && turn.state === "pending"), draft: drafting };
  const asking = shownTurns.some((turn) => turn.state === "pending" && asksNotebook(turn));
  const shownRunning = running[project] ?? null;
  const analyzing = shownRunning !== null;
  const stopShownInHistory =
    stopped !== null &&
    turns.some(
      (turn) =>
        turn.kind === "analysis" && turn.project === project && turn.state === "failed" && turn.message === stopped.message,
    );
  const shownStop = stopShownInHistory ? null : stopped;
  const resumed = shownRunning?.resumed ?? false;
  const canAsk = !waiting && !blocked && project !== "";
  const canAnalyze = !asking && !blocked && project !== "" && !analyzing && !syncing && !consentMissing;
  const canSummarize = !waiting && !blocked && project !== "" && !consentMissing && !analyzing && !syncing;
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
  const pendingSummary = shownTurns.find(
    (turn): turn is PendingTurn => turn.kind === "summary" && turn.state === "pending",
  );
  /** Stops what the chat is creating for the project shown now; writing a draft to disk is not stopped. */
  const stopNow = useRef((_kind: CreationKind) => {});
  stopNow.current = (kind) => void cancelCreation(project, kind).catch(() => {});
  /**
   * Stops the summary or draft this panel picked up. Its command ran elsewhere, so no refusal comes back here to tell
   * of it: once the app took the stop, the panel lets it go at once, so «Запустить снова» is not held while the app
   * unwinds it, and tells it itself.
   */
  const stopPickedUp = useRef(() => {});
  stopPickedUp.current = () => {
    if (pickedUp === null) return;
    const { kind } = pickedUp;
    cancelCreation(project, kind)
      .then(() => {
        setPickedUp((current) => (current?.kind === kind ? null : current));
        setNotice(stoppedNotice(ACTION_OF[kind], CANCELLED_TEXT));
      })
      .catch(() => {});
  };
  const creatingNow: Creating | null =
    shownRunning !== null
      ? { kind: "report", stage: shownRunning.stage, startedAt: shownRunning.startedAt, stop: () => stopNow.current("analysis") }
      : pendingSummary !== undefined
        ? { kind: "sum", stage: pendingSummary.stage, startedAt: pendingSummary.startedAt, stop: () => stopNow.current("summary") }
        : drafting
          ? { kind: "doc", stage: draftStage, startedAt: draftStartedAt, stop: () => stopNow.current("draft") }
          : shownDraft?.writing
            ? { kind: "doc", stage: "saving", startedAt: draftStartedAt }
            : pickedUp !== null
              ? { kind: ACTION_OF[pickedUp.kind], stage: pickedUp.stage, startedAt: null, stop: () => stopPickedUp.current() }
              : null;
  /** Kept while its fields stay, so the analysis's poll each second does not tell the window again. */
  const creating = useMemo(
    () => creatingNow,
    [creatingNow?.kind, creatingNow?.stage, creatingNow?.startedAt, creatingNow?.stop === undefined],
  );
  const chatEmpty = project !== "" && !discussed;
  /** The row's actions start through these, so a `run` the window keeps always reaches the panel as it is now. */
  const runs = useRef({ sum: () => {}, report: () => {}, doc: () => {}, again: { sum: () => {}, report: () => {}, doc: () => {} } });
  runs.current = {
    sum: () => void summarize(),
    report: () => void analyze(),
    doc: openDraftForm,
    again: {
      sum: () => void summarize(),
      report: () => void analyze(),
      doc: () => (draftForm !== null ? void draftAt(draftForm) : openDraftForm()),
    },
  };
  const actionSet = useMemo(
    (): ActionSet => ({
      actions: [
        {
          kind: "sum",
          caption: SUMMARY_LABEL,
          label: SUMMARY_LABEL,
          hints: consentMissing ? [SUMMARY_NO_CONSENT_TEXT] : [],
          disabled: !canSummarize,
          run: () => runs.current.sum(),
        },
        {
          kind: "report",
          caption: ANALYSIS_SLOT_LABEL,
          label: ANALYSIS_SLOT_LABEL,
          hints: [ANALYSIS_COST_TEXT, ...(consentMissing ? [ANALYSIS_NO_CONSENT_TEXT] : [])],
          disabled: !canAnalyze,
          run: () => runs.current.report(),
        },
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
    [canSummarize, canAnalyze, canDraft, consentMissing, chatEmpty, creating, notice],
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

  function showLatest(requested: string) {
    latestReport(requested)
      .then((saved) => {
        if (shownProject.current === requested) setLatest(saved === null ? { state: "none" } : { state: "shown", saved });
      })
      .catch((failure) => {
        if (shownProject.current === requested) setLatest({ state: "failed", message: errorMessage(failure) });
      });
  }

  useEffect(() => {
    setLatest({ state: "none" });
    setStopped(null);
    setDraftForm(null);
    setShownDraft(null);
    setShownEdits(null);
    setEditsFailure(null);
    reworkPath.current = "";
    if (project === "") return;
    let cancelled = false;
    const startsAtOpen = analysisStarts.current;
    showLatest(project);
    analysisState(project)
      .then((found) => {
        if (cancelled || analysisStarts.current !== startsAtOpen) return;
        if (found.state === "running") {
          setRunning((current) =>
            project in current
              ? current
              : { ...current, [project]: { step: found.step, stage: found.stage, resumed: true, startedAt: null } },
          );
        } else if (found.state === "failed") {
          setStopped(found);
        }
      })
      .catch(() => {});
    const ownAtOpen = discussionStarts.current;
    creationsRunning(project)
      .then((kinds) => {
        if (cancelled || discussionStarts.current !== ownAtOpen) return;
        const next = nextPickedUp(kinds);
        if (next !== null) setPickedUp(next);
      })
      .catch(() => {});
    return () => {
      cancelled = true;
      setPickedUp(null);
    };
  }, [project]);

  /**
   * Of the creations the app tells running, the summary or else the draft to pick up — none the panel runs itself, so
   * its own is never shown twice. A summary and a draft may run together; the other is picked up once this one ends.
   */
  function nextPickedUp(kinds: CreationKind[]): PickedUp | null {
    const own = ownDiscussion.current;
    const kind = kinds.includes("summary") && !own.summary ? "summary" : kinds.includes("draft") && !own.draft ? "draft" : null;
    return kind === null ? null : { kind, stage: "sending" };
  }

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

  /**
   * Follows the summary or draft picked up, each second: its stage from the discussion's step, and its end. A summary
   * the app kept by itself, so the feed and the chat are read again; a draft it keeps for its chat.
   */
  useEffect(() => {
    if (pickedUpKind === null || project === "") return;
    let stopped = false;
    let poll: ReturnType<typeof setTimeout> | undefined;
    function look() {
      Promise.all([creationsRunning(project), discussionStep(project)])
        .then(([kinds, step]) => {
          if (stopped || pickedUpKind === null) return;
          if (kinds.includes(pickedUpKind)) {
            setPickedUp((current) => current && { ...current, stage: discussionStage(step, current.stage) });
            poll = setTimeout(look, STEP_POLL_MS);
            return;
          }
          setPickedUp(nextPickedUp(kinds));
          if (pickedUpKind === "summary") {
            reportCreated.current?.();
            setRereads((count) => count + 1);
          } else {
            showKeptDraft(project, chat);
          }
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
  }, [pickedUpKind, project]);

  useEffect(() => {
    if (reread === 0 || project === "") return;
    const requested = project;
    latestReport(requested)
      .then((saved) => {
        if (shownProject.current !== requested) return;
        setLatest((current) =>
          current.state !== "shown" ? current : saved === null ? { state: "none" } : { state: "shown", saved },
        );
      })
      .catch(() => {});
  }, [reread]);

  useEffect(() => {
    if (!analyzing || project === "") return;
    let cancelled = false;
    let poll: ReturnType<typeof setTimeout> | undefined;
    function pollStep() {
      analysisState(project)
        .then((found) => {
          if (cancelled) return;
          if (found.state === "running") {
            setRunning((current) =>
              project in current
                ? { ...current, [project]: { ...current[project], step: found.step, stage: found.stage } }
                : current,
            );
          } else if (resumed) {
            setRunning((current) => without(current, project));
            if (found.state === "failed") setStopped(found);
            else reportCreated.current?.();
            showLatest(project);
            return;
          }
          poll = setTimeout(pollStep, STEP_POLL_MS);
        })
        .catch(() => {
          if (!cancelled) poll = setTimeout(pollStep, STEP_POLL_MS);
        });
    }
    pollStep();
    return () => {
      cancelled = true;
      clearTimeout(poll);
    };
  }, [analyzing, resumed, project]);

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
          turnsNow.current.some((turn) => turn.project === project && asksNotebook(turn) && turn.state === "pending");
        if (waitsHere) {
          deferredReads.current.add(project);
          return;
        }
        const kept: Turn[] = keptRemarks(discussion).map((remark): Turn => {
          if (remark.kind === "document") return documentTurn(++lastId.current, project, remark.path, caption);
          if (remark.kind === "edits") return editsTurn(++lastId.current, project, remark.summary, caption);
          if (remark.kind === "task") return taskTurn(++lastId.current, project, remark.text);
          const summary = remark.kind === "summary";
          return {
            id: ++lastId.current,
            kind: remark.kind,
            project,
            question: summary ? SUMMARY_LABEL : remark.question,
            askedOf: caption,
            wait: summary ? SUMMARY_WAIT : QUESTION_WAIT,
            state: "answered",
            answer: remark.answer,
            ...(remark.kind === "summary" ? { file: remark.file, fileDeleted: remark.fileDeleted } : {}),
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

  const highlightedId =
    highlight === undefined
      ? undefined
      : shownTurns.find((turn) => turn.kind === "summary" && turn.state === "answered" && turn.file === highlight.file)?.id;
  const highlightedTurn = useRef<HTMLLIElement>(null);
  /** Runs after the scroll to the end above, so the summary asked for is what stays in view. */
  const highlightRequest = highlight?.id;
  useEffect(() => {
    if (highlightedId !== undefined) highlightedTurn.current?.scrollIntoView?.({ block: "center" });
  }, [highlightedId, highlightRequest]);

  function settle(id: number, outcome: Outcome) {
    setTurns((current) => current.map((turn) => (turn.id === id ? { ...turn, ...outcome } : turn)));
  }

  /**
   * Adds a pending turn and settles it with what `run`, told the turn's id, brings. A question refused for the login
   * leaves no turn: it waits in the box for the login over the window and goes again as a new one.
   */
  async function start(kind: Turn["kind"], shown: string, wait: string, run: (id: number) => Promise<Outcome>) {
    const id = ++lastId.current;
    setEditsFailure(null);
    if (kind === "summary" || kind === "analysis") setNotice(null);
    if (kind === "summary") discussionStarts.current += 1;
    setTurns((current) => [
      ...current,
      {
        id,
        kind,
        project,
        question: shown,
        askedOf: askedOf(project, provider),
        wait,
        state: "pending",
        startedAt: Date.now(),
        stage: "sending",
      },
    ]);
    try {
      settle(id, await run(id));
    } catch (failure) {
      if (kind === "question" && isCommandError(failure, "login_required")) {
        setTurns((current) => current.filter((turn) => turn.id !== id));
        return;
      }
      if (isCommandError(failure, "cancelled")) {
        setTurns((current) => current.filter((turn) => turn.id !== id));
        if (kind === "summary") setNotice(stoppedNotice("sum", errorMessage(failure)));
        if (kind === "analysis") setNotice(stoppedNotice("report", errorMessage(failure)));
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
    await start("question", asked, QUESTION_WAIT, async () => {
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

  /** Kept in the discussion as a question's answer is, so it shares the guard against reads that overlap it. */
  async function summarize() {
    if (!canSummarize) return;
    const askedFor = project;
    await start("summary", SUMMARY_LABEL, SUMMARY_WAIT, async (id) => {
      const stopWatching = watchDiscussionStep(askedFor, (step) =>
        setWait(id, step === "materials" ? MATERIALS_WAIT : SUMMARY_WAIT, step),
      );
      try {
        const summary = await summarizeProject(askedFor, chat);
        answeredIn.current[askedFor] = (answeredIn.current[askedFor] ?? 0) + 1;
        onChatChanged?.(chat, alive.current);
        reportCreated.current?.();
        return { state: "answered", answer: summary.answer, warnings: summary.warnings, file: summary.path ?? undefined };
      } finally {
        stopWatching();
      }
    });
    rereadIfDeferred(askedFor);
  }

  /** Tells `onStep`, until stopped, the step of the folder's summary or draft now, null while none is told. */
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

  /** Words the pending turn's wait and moves its stage on by the step told; no step leaves the stage where it was. */
  function setWait(id: number, wait: string, step: DiscussionStep | null) {
    setTurns((current) =>
      current.map((turn) => {
        if (turn.id !== id || turn.state !== "pending") return turn;
        const stage = discussionStage(step, turn.stage);
        return turn.wait !== wait || turn.stage !== stage ? { ...turn, wait, stage } : turn;
      }),
    );
  }

  function rereadIfDeferred(folder: string) {
    if (deferredReads.current.delete(folder) && shownProject.current === folder) setRereads((count) => count + 1);
  }

  /**
   * The report it brings replaces the latest one only if its folder is still the one shown; a reply to opening the
   * folder that comes after it starts is stale, since the app forgets the failure it may tell of.
   */
  async function analyze() {
    if (!canAnalyze) return;
    const startedFor = project;
    analysisStarts.current++;
    setStopped(null);
    setRunning((current) => ({
      ...current,
      [startedFor]: { step: null, stage: "sending", resumed: false, startedAt: Date.now() },
    }));
    try {
      await start("analysis", ANALYSIS_LABEL, "Идёт анализ…", async () => {
        const saved = await analyzeProject(startedFor);
        if (shownProject.current === startedFor) setLatest({ state: "none" });
        reportCreated.current?.();
        return { state: "reported", saved };
      });
    } finally {
      setRunning((current) => without(current, startedFor));
    }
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

  /** What the window tells of a stopped creation; starting again clears it and runs that kind as it is now. */
  function stoppedNotice(kind: "sum" | "report" | "doc", told: string): StopNotice {
    return {
      kind,
      told,
      at: Date.now(),
      again: () => {
        setNotice(null);
        runs.current.again[kind]();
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
    discussionStarts.current += 1;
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
        setNotice(stoppedNotice("doc", errorMessage(failure)));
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

  function openSummaryFile(file: string) {
    void openView(file, null, () => openCreated(project, "summary", file));
  }

  function openSource(pkg: string, cited: string) {
    void openView(pkg, cited, () => openCitation(project, pkg, cited), project);
  }

  function openCited(citation: Citation) {
    const { report, package: pkg, cited_text: cited } = citation;
    if (report) void openView(report.path, cited, () => openReportCitation(project, report.path, cited));
    else if (pkg !== null) openSource(pkg, cited);
  }

  function closeDocument() {
    lastOpen.current++;
    setOpened(null);
  }

  const analysis = (
    <Fragment key="analysis">
      {shownRunning ? (
        <p role="status" className="analysis-step">
          {shownRunning.step === null ? "Анализ…" : `Анализ: ${shownRunning.step}`}
        </p>
      ) : (
        <button
          type="button"
          className="chat-prepared-button"
          disabled={!canAnalyze}
          aria-describedby={consentMissing ? `${ANALYSIS_COST_ID} ${ANALYSIS_NO_CONSENT_ID}` : ANALYSIS_COST_ID}
          onClick={() => void analyze()}
        >
          {ANALYSIS_LABEL}
        </button>
      )}
      <p id={ANALYSIS_COST_ID} className="chat-prepared-note">
        {ANALYSIS_COST_TEXT}
      </p>
      {consentMissing && (
        <p id={ANALYSIS_NO_CONSENT_ID} className="hint">
          {ANALYSIS_NO_CONSENT_TEXT}
        </p>
      )}
    </Fragment>
  );
  const summary = (
    <Fragment key="summary">
      <button
        type="button"
        className="chat-prepared-button"
        disabled={!canSummarize}
        aria-describedby={consentMissing ? SUMMARY_NO_CONSENT_ID : undefined}
        onClick={() => void summarize()}
      >
        {SUMMARY_LABEL}
      </button>
      {consentMissing && (
        <p id={SUMMARY_NO_CONSENT_ID} className="hint">
          {SUMMARY_NO_CONSENT_TEXT}
        </p>
      )}
    </Fragment>
  );
  const draft = (
    <Fragment key="draft">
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
    </Fragment>
  );
  /** Drawn here only when no window takes them into the feed's row. */
  const actions = inRow ? null : [analysis, summary, draft];

  return (
    <section aria-label="Чат с блокнотом" className="chat">
      <h2>Чат с блокнотом</h2>
      <div className="chat-scroll" ref={scroller}>
        {shownStop !== null &&
          (shownStop.kind === "not_synced" ? (
            <p role="status" className="chat-hint">
              {shownStop.message}
            </p>
          ) : (
            <p role="alert" className="error">
              {shownStop.message}
            </p>
          ))}
        {discussionError !== null && (
          <p role="alert" className="error">
            {discussionError}
          </p>
        )}
        {latest.state === "failed" && (
          <p role="alert" className="error">
            {latest.message}
          </p>
        )}
        {latest.state === "shown" && (
          <div className="chat-latest">
            <p className="chat-asked-of">Последний отчёт</p>
            <ReportCard saved={latest.saved} onOpen={(pkg, cited) => void openSource(pkg, cited)} />
          </div>
        )}
        {shownTurns.length === 0 ? (
          latest.state === "none" &&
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
                onOpenSource={(pkg, cited) => void openSource(pkg, cited)}
                onShowFile={onShowFile}
                onOpenSummary={openSummaryFile}
                highlighted={turn.id === highlightedId}
                highlightRef={highlightedTurn}
              />
            ))}
          </ol>
        )}
      </div>
      <div className="chat-prepared">
        {actions}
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
          <button type="submit" disabled={!canAsk || question.trim() === ""}>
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
