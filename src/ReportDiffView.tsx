import { useEffect, useRef, useState } from "react";

import { compareReport, errorMessage } from "./api";
import type {
  ComparedFile,
  Layer,
  MismatchItem,
  PairReport,
  Place,
  PlaceNow,
  ReportComparison,
} from "./api";
import {
  LAYER_MISSING,
  LAYER_NAMES,
  MISMATCH_KIND_NAMES,
  UNKNOWN_MISMATCH_KIND,
} from "./kinds";

/** What a fresh read of the feed says of a report whose files could not be read: still listed, or gone. */
export type ReportVerdict = "listed" | "missing";

type Shown =
  | { state: "loading" }
  | { state: "shown"; comparison: ReportComparison }
  | { state: "failed"; message: string };

type CheckedPair = Extract<PairReport, { state: "checked" }>;

/** One item of a checked pair with where each of its places stands now, in the order of its places. */
type Finding = { pair: CheckedPair; item: MismatchItem; now: PlaceNow[] };

/** A place of a finding with its number in the view, (1), (2)…, by its order in the item. */
type Numbered = { number: number; place: Place; now: PlaceNow };

const TITLE = "Сверка";
const SHORT_SHA_CHARS = 7;
const UNCOMMITTED_MARK = " + незакоммиченные правки";
/** Lines shown around a place's lines before the rest is folded. */
const CONTEXT_LINES = 2;
const FINDING_FORMS: PluralForms = ["находка", "находки", "находок"];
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
const LINE_FORMS: PluralForms = ["строка", "строки", "строк"];

type PluralForms = [one: string, few: string, many: string];

/** "1 находка", "3 находки", "5 находок", "11 находок". */
function counted(count: number, [one, few, many]: PluralForms): string {
  const tens = count % 100;
  const ones = count % 10;
  if (ones === 1 && tens !== 11) return `${count} ${one}`;
  if (ones >= 2 && ones <= 4 && (tens < 12 || tens > 14))
    return `${count} ${few}`;
  return `${count} ${many}`;
}

function findingsOf(comparison: ReportComparison): Finding[] {
  return comparison.report.pairs.flatMap((pair, at) =>
    pair.state === "checked"
      ? pair.items.map((item, itemAt) => ({
          pair,
          item,
          now: comparison.places_now[at]?.[itemAt] ?? [],
        }))
      : [],
  );
}

function numbered(finding: Finding): Numbered[] {
  return finding.item.places.map((place, at) => ({
    number: at + 1,
    place,
    now: finding.now[at] ?? { state: "gone" },
  }));
}

function commitLabel(comparison: ReportComparison): string {
  const report = comparison.report;
  if (report.commit === null) return "вне git";
  return `коммит ${report.commit.slice(0, SHORT_SHA_CHARS)}${report.uncommitted ? UNCOMMITTED_MARK : ""}`;
}

/** "(1) docs/client/a.md" for a list row; several places of a side joined, none as "—". */
function sideSummary(places: Numbered[]): string {
  return places.length === 0
    ? "—"
    : places.map(({ number, place }) => `(${number}) ${place.path}`).join(", ");
}

/** "(1) docs/client/a.md:6–6", or "(1) brief.pdf, стр. 2"; a found place by its lines now. */
function placeTitle({ number, place, now }: Numbered): string {
  if (place.page !== undefined)
    return `(${number}) ${place.path}, стр. ${place.page}`;
  const [from, to] =
    now.state === "found"
      ? [now.line_from, now.line_to]
      : [place.line_from, place.line_to];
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
  step.current = (by) =>
    setCurrent((at) =>
      Math.min(Math.max(at + by, 0), Math.max(findings.length - 1, 0)),
    );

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
        <div
          role="group"
          aria-label="Вид сравнения"
          className="report-diff-modes"
        >
          {(
            [
              ["split", "Рядом"],
              ["unified", "Одной колонкой"],
            ] as const
          ).map(([value, label]) => (
            <button
              key={value}
              type="button"
              aria-pressed={mode === value}
              onClick={() => setMode(value)}
            >
              {label}
            </button>
          ))}
        </div>
        {finding !== undefined && (
          <button
            type="button"
            className="button-primary"
            onClick={() => onDiscuss(discussText(when, current + 1, finding))}
          >
            Обсудить в чате
          </button>
        )}
        <button
          ref={closeButton}
          type="button"
          className="button-quiet"
          onClick={onClose}
        >
          Закрыть
        </button>
      </header>
      {(shown.state === "loading" ||
        (shown.state === "failed" && verdict === undefined)) && (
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
                        {at + 1}. {kindName(one.item)}
                      </span>
                      <span className="report-diff-list-places">
                        {sideSummary(
                          places.filter(
                            ({ place }) => place.layer === one.pair.left,
                          ),
                        )}{" "}
                        ↔{" "}
                        {sideSummary(
                          places.filter(
                            ({ place }) => place.layer === one.pair.right,
                          ),
                        )}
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
  const text = withoutFootnotes(item.text).replace(/\s+/g, " ").trim();
  const places = numbered(finding).map(placeTitle).join("; ");
  const head = `Сверка ${when}, находка ${position} — ${kindName(item)} (${LAYER_NAMES[pair.left]} ↔ ${LAYER_NAMES[pair.right]})`;
  return `${head}: ${text}${places === "" ? "" : ` Места: ${places}`}`;
}

/** The notebook's footnote marks, "[2]", "[2, 5]", "[5-7]", with the space before them; a Markdown link's text is not one. */
const FOOTNOTE_MARK = /\s*\[\d+(?:\s*[,–-]\s*\d+)*\](?!\()/g;

/** The item's text without the notebook's footnotes: the view numbers its places itself. */
function withoutFootnotes(text: string): string {
  return text.replace(FOOTNOTE_MARK, "");
}

function kindName(item: MismatchItem): string {
  return item.kind === null
    ? UNKNOWN_MISMATCH_KIND
    : MISMATCH_KIND_NAMES[item.kind];
}

function FindingView({
  position,
  finding,
  files,
  mode,
}: {
  position: number;
  finding: Finding;
  files: ComparedFile[];
  mode: ViewMode;
}) {
  const places = numbered(finding);
  const { left, right } = finding.pair;
  return (
    <article aria-label={`Находка ${position}`} className="report-diff-finding">
      <p className="report-diff-finding-head">
        <span
          className={`mismatch-kind mismatch-kind--${finding.item.kind ?? "unknown"}`}
        >
          {kindName(finding.item)}
        </span>
        <span className="report-layers">
          {LAYER_NAMES[left]} ↔ {LAYER_NAMES[right]}
        </span>
      </p>
      <p className="report-diff-text">{withoutFootnotes(finding.item.text)}</p>
      {places.length === 0 ? (
        <p className="report-diff-note">без точных строк</p>
      ) : (
        <>
          <div className={`report-diff-sides report-diff-sides--${mode}`}>
            <Side
              sign="−"
              layer={left}
              places={places.filter(({ place }) => place.layer === left)}
              files={files}
            />
            <Side
              sign="+"
              layer={right}
              places={places.filter(({ place }) => place.layer === right)}
              files={files}
            />
          </div>
          <AlsoCited
            places={places.filter(
              ({ place }) => place.layer !== left && place.layer !== right,
            )}
            files={files}
          />
        </>
      )}
    </article>
  );
}

function Side({
  sign,
  layer,
  places,
  files,
}: {
  sign: string;
  layer: Layer;
  places: Numbered[];
  files: ComparedFile[];
}) {
  const name = `${sign} ${LAYER_NAMES[layer]}`;
  return (
    <section
      aria-label={name}
      className={`report-diff-side report-diff-side--${layer}`}
    >
      <h3 className="report-diff-side-title">{name}</h3>
      {places.length === 0 && (
        <p className="report-diff-band">
          Соответствующей строки нет — в этом файле об этом ничего не сказано
        </p>
      )}
      {places.map((one) => (
        <PlaceView key={one.number} one={one} files={files} sign={sign} />
      ))}
    </section>
  );
}

/** Places of a layer outside the finding's pair, under both sides. */
function AlsoCited({
  places,
  files,
}: {
  places: Numbered[];
  files: ComparedFile[];
}) {
  if (places.length === 0) return null;
  return (
    <section
      aria-label="Также цитируется"
      className="report-diff-side report-diff-also"
    >
      <h3 className="report-diff-side-title">Также цитируется</h3>
      {places.map((one) => (
        <PlaceView key={one.number} one={one} files={files} sign="" />
      ))}
    </section>
  );
}

/** What the view says of a place whose quote it cannot show in its file. */
const ABSENT_NOTES: Record<Exclude<PlaceNow["state"], "found">, string> = {
  changed: "Фрагмент изменён после сверки",
  not_sent: "Файл в проекте, но сейчас не отправляется в блокнот",
  gone: "Файл больше не в проекте",
};

function PlaceView({
  one,
  files,
  sign,
}: {
  one: Numbered;
  files: ComparedFile[];
  sign: string;
}) {
  const { now, place } = one;
  return (
    <div className={`report-diff-place report-diff-place--${place.layer}`}>
      <p className="report-diff-place-title">{placeTitle(one)}</p>
      {now.state === "found" && now.moved_from !== null && (
        <p className="report-diff-note">
          строки сдвинулись после сверки (было {now.moved_from[0]}–
          {now.moved_from[1]})
        </p>
      )}
      {now.state === "found" && (
        <Excerpt file={files[now.file]} now={now} sign={sign} />
      )}
      {now.state !== "found" && (
        <div className="report-diff-band">
          <p>{ABSENT_NOTES[now.state]}. Блокнот цитировал:</p>
          <blockquote>{place.cited_text}</blockquote>
        </div>
      )}
    </div>
  );
}

/** "техническая документация ↔ код: не проверена — нет кода" for a pair the analysis did not check. */
function uncheckedNote(pair: PairReport): string | null {
  const layers = `${LAYER_NAMES[pair.left]} ↔ ${LAYER_NAMES[pair.right]}`;
  if (pair.state === "not_checked")
    return `${layers}: не проверена — ${LAYER_MISSING[pair.missing]}`;
  if (pair.state === "package_failed")
    return `${layers}: не проверена — пакет «${pair.package}» не собран: ${pair.reason}`;
  return null;
}

function UncheckedPairs({ pairs }: { pairs: PairReport[] }) {
  const notes = pairs
    .map(uncheckedNote)
    .filter((note): note is string => note !== null);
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

/** The file's lines around the place, numbered; the place's lines lit, the quote in them marked, the rest folded. */
function Excerpt({
  file,
  now,
  sign,
}: {
  file: ComparedFile;
  now: FoundNow;
  sign: string;
}) {
  const lines = file.text.split("\n");
  if (lines.length > 1 && lines[lines.length - 1] === "") lines.pop();
  const starts: number[] = [];
  lines.reduce((at, line) => {
    starts.push(at);
    return at + line.length + 1;
  }, 0);
  const [shownFrom, setShownFrom] = useState(
    Math.max(1, now.line_from - CONTEXT_LINES),
  );
  const [shownTo, setShownTo] = useState(
    Math.min(lines.length, now.line_to + CONTEXT_LINES),
  );

  const rows = [];
  for (let number = shownFrom; number <= shownTo; number++) {
    const line = lines[number - 1].replace(/\r$/, "");
    const lit = number >= now.line_from && number <= now.line_to;
    rows.push(
      <div
        key={number}
        className={`report-diff-line${lit ? " report-diff-line--lit" : ""}`}
      >
        <span className="report-diff-number">{number}</span>
        <span className="report-diff-sign">{lit ? sign : ""}</span>
        <code className="report-diff-code">
          {lit ? marked(line, starts[number - 1], now) : line}
        </code>
      </div>,
    );
  }
  return (
    <div className="report-diff-excerpt">
      {shownFrom > 1 && (
        <Fold count={shownFrom - 1} onOpen={() => setShownFrom(1)} />
      )}
      {rows}
      {shownTo < lines.length && (
        <Fold
          count={lines.length - shownTo}
          onOpen={() => setShownTo(lines.length)}
        />
      )}
    </div>
  );
}

function Fold({ count, onOpen }: { count: number; onOpen: () => void }) {
  return (
    <button type="button" className="report-diff-fold" onClick={onOpen}>
      ⋯ {counted(count, LINE_FORMS)} без расхождений — развернуть
    </button>
  );
}

/** The line with the part of the quote it holds marked; `start` is where the line starts in the file's text. */
function marked(line: string, start: number, now: FoundNow) {
  const from = Math.max(now.mark_from, start) - start;
  const to = Math.min(now.mark_to, start + line.length) - start;
  if (from >= to) return line;
  return (
    <>
      {line.slice(0, from)}
      <mark>{line.slice(from, to)}</mark>
      {line.slice(to)}
    </>
  );
}
