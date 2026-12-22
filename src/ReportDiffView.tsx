import { Fragment, ReactNode, useEffect, useRef, useState } from "react";

import { compareReport, errorMessage } from "./api";
import type { ComparedFile, MismatchItem, PairReport, Place, PlaceNow, ReportComparison } from "./api";
import { LAYER_MISSING, LAYER_NAMES } from "./kinds";
import { withMarks } from "./sourceView";
import { byLayer, counted, MismatchCard, mismatchText, mismatchTitle, MismatchSides, Told } from "./mismatch";

/** What a fresh read of the feed says of a report whose files could not be read: still listed, or gone. */
export type ReportVerdict = "listed" | "missing";

type Shown = { state: "loading" } | { state: "shown"; comparison: ReportComparison } | { state: "failed"; message: string };

type CheckedPair = Extract<PairReport, { state: "checked" }>;

/** One item of a checked pair with where each of its places stands now, in the order of its places. */
type Finding = { pair: CheckedPair; item: MismatchItem; now: PlaceNow[] };

/** A place of a finding with its number in the chat's question, (1), (2)…, by its order in the item. */
type Numbered = { number: number; place: Place; now: PlaceNow };

const TITLE = "Сверка";
const SHORT_SHA_CHARS = 7;
const UNCOMMITTED_MARK = " + незакоммиченные правки";
/** Lines shown around a place's lines before the rest is folded. */
const CONTEXT_LINES = 2;
const FINDING_FORMS: [string, string, string] = ["находка", "находки", "находок"];
const VIEW_KEY = "livingdocs.reportDiff.view";

/** Both sides in two columns, or one after the other. */
type ViewMode = "split" | "unified";

/** The chosen view, kept in `localStorage`: it is the window's state, not the project's data. */
function useStoredView(): [ViewMode, (mode: ViewMode) => void] {
  const [mode, setMode] = useState<ViewMode>(() => {
    try {
      return localStorage.getItem(VIEW_KEY) === "unified" ? "unified" : "split";
    } catch {
      return "split";
    }
  });
  const change = (next: ViewMode) => {
    setMode(next);
    try {
      localStorage.setItem(VIEW_KEY, next);
    } catch {
      // A window without storage keeps the choice for this run only.
    }
  };
  return [mode, change];
}
const LINE_FORMS: [string, string, string] = ["строка", "строки", "строк"];

function findingsOf(comparison: ReportComparison): Finding[] {
  return comparison.report.pairs.flatMap((pair, at) =>
    pair.state === "checked"
      ? pair.items.map((item, itemAt) => ({ pair, item, now: comparison.places_now[at]?.[itemAt] ?? [] }))
      : [],
  );
}

function numbered(finding: Finding): Numbered[] {
  return finding.item.places.map((place, at) => ({ number: at + 1, place, now: finding.now[at] ?? { state: "gone" } }));
}

function commitLabel(comparison: ReportComparison): string {
  const report = comparison.report;
  if (report.commit === null) return "вне git";
  return `коммит ${report.commit.slice(0, SHORT_SHA_CHARS)}${report.uncommitted ? UNCOMMITTED_MARK : ""}`;
}

/** The files of a side for a list row, each once; none as "—". */
function sideSummary(places: Numbered[]): string {
  return places.length === 0 ? "—" : [...new Set(places.map(({ place }) => place.path))].join(", ");
}

/** For the chat's question: "(1) docs/client/a.md:6–6", or "(1) brief.pdf, стр. 2"; a found place by its lines now. */
function placeTitle({ number, place, now }: Numbered): string {
  if (place.page !== undefined) return `(${number}) ${place.path}, стр. ${place.page}`;
  const [from, to] = now.state === "found" ? [now.line_from, now.line_to] : [place.line_from, place.line_to];
  return `(${number}) ${place.path}:${from}–${to}`;
}

/**
 * The mismatch report of the feed over the whole window: its findings listed on the left, the current one on the right
 * as both sides of its pair, each place shown in its file around its lines. A report that cannot be read is told by
 * `onFailed`, and the view waits for `verdict`, the feed read again, to tell a deleted file from another refusal.
 */
export function ReportDiffView({
  root,
  path,
  when,
  onClose,
  onDiscuss,
  onFailed,
  verdict,
}: {
  root: string;
  path: string;
  when: string;
  onClose: () => void;
  onDiscuss: (text: string) => void;
  onFailed: () => void;
  verdict?: ReportVerdict;
}) {
  const [shown, setShown] = useState<Shown>({ state: "loading" });
  const [current, setCurrent] = useState(0);
  const [mode, setMode] = useStoredView();
  const closeButton = useRef<HTMLButtonElement>(null);
  const onCloseRef = useRef(onClose);
  onCloseRef.current = onClose;
  const onFailedRef = useRef(onFailed);
  onFailedRef.current = onFailed;
  const step = useRef((_by: number) => {});

  useEffect(() => {
    const returnTo = document.activeElement as HTMLElement | null;
    closeButton.current?.focus();
    const onKey = (event: KeyboardEvent) => {
      if (document.querySelector('[aria-modal="true"]')) return;
      if (event.key === "Escape") onCloseRef.current();
      if (event.key === "F7") {
        event.preventDefault();
        step.current(event.shiftKey ? -1 : 1);
      }
    };
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("keydown", onKey);
      returnTo?.focus?.();
    };
  }, []);

  useEffect(() => {
    let cancelled = false;
    setShown({ state: "loading" });
    compareReport(root, path)
      .then((comparison) => {
        if (!cancelled) setShown({ state: "shown", comparison });
      })
      .catch((failure) => {
        if (cancelled) return;
        setShown({ state: "failed", message: errorMessage(failure) });
        onFailedRef.current();
      });
    return () => {
      cancelled = true;
    };
  }, [root, path]);

  const findings = shown.state === "shown" ? findingsOf(shown.comparison) : [];
  const finding = findings[current];
  step.current = (by) => setCurrent((at) => Math.min(Math.max(at + by, 0), Math.max(findings.length - 1, 0)));

  return (
    <div role="dialog" aria-label={TITLE} className="report-diff">
      <header className="report-diff-head">
        <p className="report-diff-title">
          {shown.state === "shown"
            ? `${TITLE} · ${when} · ${commitLabel(shown.comparison)} · ${counted(findings.length, FINDING_FORMS)}`
            : `${TITLE} · ${when}`}
        </p>
        {finding !== undefined && (
          <div className="report-diff-steps">
            <button
              type="button"
              className="icon-button"
              aria-label="Предыдущая находка (Shift+F7)"
              title="Предыдущая находка (Shift+F7)"
              disabled={current === 0}
              onClick={() => step.current(-1)}
            >
              ↑
            </button>
            <p className="report-diff-position">
              Находка {current + 1} из {findings.length}
            </p>
            <button
              type="button"
              className="icon-button"
              aria-label="Следующая находка (F7)"
              title="Следующая находка (F7)"
              disabled={current === findings.length - 1}
              onClick={() => step.current(1)}
            >
              ↓
            </button>
          </div>
        )}
        <div role="group" aria-label="Вид сравнения" className="report-diff-modes">
          {(
            [
              ["split", "Рядом"],
              ["unified", "Одной колонкой"],
            ] as const
          ).map(([value, label]) => (
            <button key={value} type="button" aria-pressed={mode === value} onClick={() => setMode(value)}>
              {label}
            </button>
          ))}
        </div>
        <button ref={closeButton} type="button" className="button-quiet" onClick={onClose}>
          Закрыть
        </button>
      </header>
      {(shown.state === "loading" || (shown.state === "failed" && verdict === undefined)) && (
        <p className="modal-note">Открываю…</p>
      )}
      {shown.state === "failed" && verdict !== undefined && (
        <p role="alert" className="error">
          {verdict === "missing" ? "Файл не найден" : shown.message}
        </p>
      )}
      {shown.state === "shown" && findings.length === 0 && (
        <div className="report-diff-empty">
          <p>Несоответствий не найдено · {commitLabel(shown.comparison)}</p>
          <UncheckedPairs pairs={shown.comparison.report.pairs} />
        </div>
      )}
      {shown.state === "shown" && findings.length > 0 && (
        <div className="report-diff-body">
          <div className="report-diff-list">
            <ol aria-label="Находки" className="report-diff-list-items">
              {findings.map((one, at) => {
                const places = numbered(one);
                return (
                  <li key={at}>
                    <button
                      type="button"
                      className="report-diff-list-item"
                      aria-current={at === current ? "true" : undefined}
                      onClick={() => setCurrent(at)}
                    >
                      <span className="report-diff-list-head">
                        {at + 1}. {mismatchTitle(one.item)}
                      </span>
                      <span className="report-diff-list-places">
                        {sideSummary(places.filter(({ place }) => place.layer === one.pair.left))}{" "}
                        ↔{" "}
                        {sideSummary(places.filter(({ place }) => place.layer === one.pair.right))}
                      </span>
                    </button>
                  </li>
                );
              })}
            </ol>
            <UncheckedPairs pairs={shown.comparison.report.pairs} />
          </div>
          {finding !== undefined && (
            <FindingView
              key={current}
              position={current + 1}
              finding={finding}
              files={shown.comparison.files}
              mode={mode}
              onDiscuss={() => onDiscuss(discussText(when, current + 1, finding))}
            />
          )}
        </div>
      )}
    </div>
  );
}

/**
 * The finding quoted on one line, as the chat's question field holds it: "Сверка <когда>, находка K — <вид> (<слой> ↔
 * <слой>): <текст> Места: (1) <файл>:<строки>; (2) …".
 */
function discussText(when: string, position: number, finding: Finding): string {
  const { pair, item } = finding;
  const text = mismatchText(item).replace(/\s+/g, " ").trim();
  const places = numbered(finding).map(placeTitle).join("; ");
  const head = `Сверка ${when}, находка ${position} — ${mismatchTitle(item)} (${LAYER_NAMES[pair.left]} ↔ ${LAYER_NAMES[pair.right]})`;
  return `${head}: ${text}${places === "" ? "" : ` Места: ${places}`}`;
}

function FindingView({
  position,
  finding,
  files,
  mode,
  onDiscuss,
}: {
  position: number;
  finding: Finding;
  files: ComparedFile[];
  mode: ViewMode;
  onDiscuss: () => void;
}) {
  const { pair, item } = finding;
  const places = item.places.map((place, at) => ({ ...place, now: finding.now[at] ?? ({ state: "gone" } as const) }));
  return (
    <article aria-label={`Находка ${position}`} className="report-diff-finding">
      <MismatchCard title={mismatchTitle(item)}>
        <p>
          <Told text={mismatchText(item)} />
        </p>
        <MismatchSides
          groups={places.length === 0 ? [] : byLayer(places, [pair.left, pair.right])}
          stacked={mode === "unified"}
          render={(own) => <FilePlaces places={own} files={files} />}
        />
        <div className="problem-foot">
          <button type="button" className="button-quiet" onClick={onDiscuss}>
            Обсудить в чате
          </button>
        </div>
      </MismatchCard>
    </article>
  );
}

/** What the view says of a place whose quote it cannot show in its file. */
const ABSENT_NOTES: Record<Exclude<PlaceNow["state"], "found">, string> = {
  changed: "Фрагмент изменён после сверки",
  not_sent: "Файл в проекте, но сейчас не отправляется в блокнот",
  gone: "Файл больше не в проекте",
};

type PlaceSeen = Place & { now: PlaceNow };

/** "Строка 2", "Строки 2–4" or "Стр. 3": where the report found a quote that cannot be shown now. */
function savedLines({ page, line_from, line_to }: Pick<Place, "page" | "line_from" | "line_to">): string {
  if (page !== undefined) return `Стр. ${page}`;
  return line_from === line_to ? `Строка ${line_from}` : `Строки ${line_from}–${line_to}`;
}

/** The places of one file: those found on one excerpt of it, or of each page of a PDF, then what became of the others. */
function FilePlaces({ places, files }: { places: PlaceSeen[]; files: ComparedFile[] }) {
  const found = places.flatMap(({ now }) => (now.state === "found" ? [now] : []));
  const shown = [...new Set(found.map((now) => now.file))];
  return (
    <>
      {shown.map((file) => {
        const here = found.filter((now) => now.file === file);
        return (
          <div key={file}>
            {files[file].page !== null && <p className="report-diff-note">стр. {files[file].page}</p>}
            {here.map(
              (now, index) =>
                now.moved_from !== null && (
                  <p key={index} className="report-diff-note">
                    строки сдвинулись после сверки (было {now.moved_from[0]}–{now.moved_from[1]})
                  </p>
                ),
            )}
            <Excerpt file={files[file]} places={here} />
          </div>
        );
      })}
      {places.map(
        ({ now, cited_text, ...place }, index) =>
          now.state !== "found" && (
            <div key={index} className="report-diff-band">
              <p>
                {savedLines(place)}. {ABSENT_NOTES[now.state]}. Блокнот цитировал:
              </p>
              <blockquote>{cited_text}</blockquote>
            </div>
          ),
      )}
    </>
  );
}

/** "техническая документация ↔ код: не проверена — нет кода" for a pair the analysis did not check. */
function uncheckedNote(pair: PairReport): string | null {
  const layers = `${LAYER_NAMES[pair.left]} ↔ ${LAYER_NAMES[pair.right]}`;
  if (pair.state === "not_checked") return `${layers}: не проверена — ${LAYER_MISSING[pair.missing]}`;
  if (pair.state === "package_failed") return `${layers}: не проверена — пакет «${pair.package}» не собран: ${pair.reason}`;
  return null;
}

function UncheckedPairs({ pairs }: { pairs: PairReport[] }) {
  const notes = pairs.map(uncheckedNote).filter((note): note is string => note !== null);
  if (notes.length === 0) return null;
  return (
    <div className="report-diff-notes">
      {notes.map((note) => (
        <p key={note}>{note}</p>
      ))}
    </div>
  );
}

type FoundNow = Extract<PlaceNow, { state: "found" }>;

/** The file's lines around its places, numbered; the lines of a place lit, the quotes in them marked, the rest folded. */
function Excerpt({ file, places }: { file: ComparedFile; places: FoundNow[] }) {
  const lines = file.text.split("\n");
  if (lines.length > 1 && lines[lines.length - 1] === "") lines.pop();
  /** The first lines of the folds opened by the reader. */
  const [unfolded, setUnfolded] = useState<ReadonlySet<number>>(new Set());
  const isNear = (number: number) => places.some((now) => number >= now.line_from - CONTEXT_LINES && number <= now.line_to + CONTEXT_LINES);

  const rows: ReactNode[] = [];
  let start = 0;
  let fold: { from: number; rows: ReactNode[] } | null = null;
  const close = () => {
    if (fold === null) return;
    const { from, rows: hidden } = fold;
    if (unfolded.has(from)) rows.push(...hidden);
    else rows.push(<Fold key={`fold${from}`} count={hidden.length} onOpen={() => setUnfolded(new Set([...unfolded, from]))} />);
    fold = null;
  };
  lines.forEach((raw, index) => {
    const number = index + 1;
    const line = raw.replace(/\r$/, "");
    const lit = places.filter((now) => number >= now.line_from && number <= now.line_to);
    const row = (
      <div key={number} className={`report-diff-line${lit.length > 0 ? " report-diff-line--lit" : ""}`}>
        <span className="report-diff-number">{number}</span>
        <code className="report-diff-code">{lit.length > 0 ? marked(line, start, lit) : line}</code>
      </div>
    );
    start += raw.length + 1;
    if (isNear(number)) {
      close();
      rows.push(row);
    } else {
      fold ??= { from: number, rows: [] };
      fold.rows.push(row);
    }
  });
  close();
  return <div className="report-diff-excerpt">{rows}</div>;
}

function Fold({ count, onOpen }: { count: number; onOpen: () => void }) {
  return (
    <button type="button" className="report-diff-fold" onClick={onOpen}>
      ⋯ {counted(count, LINE_FORMS)} без расхождений — развернуть
    </button>
  );
}

/** The line with the parts of the quotes it holds marked; `start` is where the line starts in the file's text. */
function marked(line: string, start: number, places: FoundNow[]) {
  const pieces = withMarks(
    [{ text: line, offset: start }],
    places.map((now) => ({ start: now.mark_from, end: now.mark_to })),
  );
  return pieces.map((piece, index) => <Fragment key={index}>{piece}</Fragment>);
}
