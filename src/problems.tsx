import { KeyboardEvent, MouseEvent, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";

import { errorMessage, FileProblem, fileProblems, FileProblems, ProblemNote, ProblemSide } from "./api";
import { LAYER_NAMES } from "./kinds";
import type { Mark } from "./marks";
import { linksOf } from "./markdown";

const SOURCE_LABELS: Record<FileProblem["source"], string> = { analysis: "сверка", syntax: "синтаксис" };

type Filter = "all" | FileProblem["source"];
const FILTERS: [Filter, string][] = [
  ["all", "Все"],
  ["analysis", "Сверка"],
  ["syntax", "Синтаксис"],
];

/** The pointer crosses a gap between a place and its card: the card waits for it this long. */
const LEAVE_MS = 160;
/** The gap between a line and the card under it, as `.problem-card` has it in the text. */
const CARD_GAP = 8;

type Looked =
  | { state: "looking" }
  | { state: "failed"; message: string }
  | { state: "stale" }
  | { state: "found"; problems: FileProblem[]; notes: ProblemNote[] };

/** What to look for problems in: a file of the project at `root`, its text as the window shows it. */
export type Subject = { root: string; path: string; page: number | null; text: string; markdown: boolean };

const NONE: FileProblem[] = [];

function lookedUp(answer: FileProblems, text: string): Looked {
  if (answer.text !== text) return { state: "stale" };
  return { state: "found", problems: answer.problems, notes: answer.notes };
}

/** The problems of the shown file, looked for once it is shown, and which of them are listed and have their cards open. */
export function useProblems(subject: Subject | null) {
  const [looked, setLooked] = useState<Looked>({ state: "looking" });
  const [filter, setFilter] = useState<Filter>("all");
  const [open, setOpen] = useState<ReadonlySet<number>>(new Set());
  const { root, path, page, text, markdown } = subject ?? { root: null, path: "", page: null, text: "", markdown: false };

  useEffect(() => {
    setLooked({ state: "looking" });
    setFilter("all");
    setOpen(new Set());
    if (root === null) return;
    let live = true;
    fileProblems(root, path, page, markdown ? linksOf(text) : [])
      .then((answer) => live && setLooked(lookedUp(answer, text)))
      .catch((failure) => live && setLooked({ state: "failed", message: errorMessage(failure) }));
    return () => {
      live = false;
    };
  }, [root, path, page, text, markdown]);

  const problems = looked.state === "found" ? looked.problems : NONE;
  const listed = useMemo(
    () => problems.map((_, id) => id).filter((id) => filter === "all" || problems[id].source === filter),
    [problems, filter],
  );
  const marks = useMemo<Mark[]>(
    () =>
      listed.flatMap((id) => {
        const spot = problems[id].spot;
        return spot === null ? [] : [{ start: spot.from, end: spot.to, problem: id }];
      }),
    [problems, listed],
  );
  return {
    looked,
    problems,
    listed,
    marks,
    filter,
    open,
    setOpen,
    narrow: (next: Filter) => {
      setFilter(next);
      setOpen(new Set());
    },
    toggle: (ids: number[]) =>
      setOpen((now) => {
        const folding = ids.some((id) => now.has(id));
        const next = new Set(now);
        ids.forEach((id) => (folding ? next.delete(id) : next.add(id)));
        return next;
      }),
  };
}

export type Problems = ReturnType<typeof useProblems>;

/** The numbers of the problems whose place `target` is in, or null outside any. */
export function idsAt(target: EventTarget): number[] | null {
  const place = target instanceof Element ? target.closest<HTMLElement>("[data-problems]") : null;
  return place === null ? null : (place.dataset.problems ?? "").split(" ").map(Number);
}

export const placeOf = (within: Element | null, id: number) =>
  within?.querySelector<HTMLElement>(`[data-problems~="${id}"]`) ?? null;

function placeName(side: ProblemSide): string {
  const file = side.path.split("/").pop();
  return side.page === null ? `${file}:${side.line}` : `${file}, стр. ${side.page}`;
}

function Quote({ side }: { side: ProblemSide }) {
  return (
    <div className="problem-side">
      <span className={`problem-layer problem-layer--${side.layer}`}>{LAYER_NAMES[side.layer]}</span>
      <q className={side.layer === "code" ? "problem-quote problem-quote--code" : "problem-quote"}>{side.quote}</q>
      <span className="problem-at" title={side.path}>
        {placeName(side)}
      </span>
    </div>
  );
}

/** Points the card's corner at the place it tells of. */
function pointCorner(card: HTMLElement | null) {
  const place = placeOf(card?.closest(".modal") ?? null, Number(card?.dataset.card))?.getClientRects()[0];
  if (!card || !place) return;
  const box = card.getBoundingClientRect();
  const at = place.left + Math.min(place.width / 2, 60) - box.left - 7;
  card.style.setProperty("--corner", `${Math.max(14, Math.min(at, box.width - 28))}px`);
}

/** Why a place is underlined: the same card in the text under its line and floating over it. */
export function ProblemCard({ id, problem, onFold }: { id: number; problem: FileProblem; onFold: () => void }) {
  const card = useRef<HTMLDivElement>(null);
  const [here, ...others] = problem.sides;
  /** What the place is set against is a place of another layer: two of one layer agree. */
  const there = others.find((side) => side.layer !== here.layer);
  const rest = others.filter((side) => side !== there);

  /** The card floating over the text opens in it by a click anywhere else on it. */
  function fold(event: MouseEvent) {
    event.stopPropagation();
    onFold();
  }

  useLayoutEffect(() => pointCorner(card.current));

  return (
    <div ref={card} role="group" aria-label={problem.title} data-card={id} className={`problem-card problem-card--${problem.severity}`}>
      <div className="problem-head">
        <span aria-hidden="true" className="problem-sign">
          !
        </span>
        <b>{problem.title}</b>
        <span className="problem-source">{SOURCE_LABELS[problem.source]}</span>
        <button type="button" className="problem-fold" aria-label="Свернуть пояснение" onClick={fold}>
          <svg aria-hidden="true" width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
            <path d="M4 10l4-4 4 4" />
          </svg>
        </button>
      </div>
      <p>{problem.text}</p>
      {here && (
        <div className={there ? "problem-sides" : "problem-sides problem-sides--one"}>
          <Quote side={here} />
          {there && (
            <>
              <span className="problem-differs" role="img" aria-label="расходится с">
                ≠
              </span>
              <Quote side={there} />
            </>
          )}
        </div>
      )}
      {rest.length > 0 && (
        <ul aria-label="Другие места" className="problem-rest">
          {rest.map((side, index) => (
            <li key={index}>
              <Quote side={side} />
            </li>
          ))}
        </ul>
      )}
      {problem.missing !== null && (
        <p className="problem-missing">
          Не хватает <kbd>{problem.missing}</kbd>
        </p>
      )}
    </div>
  );
}

/** Where the floating cards go: under the hovered line, as wide as cards opened in its `row` would be. */
type Hovered = { ids: number[]; row: HTMLElement; place: HTMLElement };

/** Hovering a place shows its cards over the text, so no line moves; they stay while the pointer is on them. */
export function useHover(toggle: (ids: number[]) => void) {
  const [hovered, setHovered] = useState<Hovered | null>(null);
  const leaving = useRef<number | undefined>(undefined);
  const stay = () => window.clearTimeout(leaving.current);
  const hide = () => {
    stay();
    setHovered(null);
  };
  useEffect(() => stay, []);
  return {
    hovered,
    hide,
    stay,
    toggle,
    leave: () => {
      stay();
      leaving.current = window.setTimeout(() => setHovered(null), LEAVE_MS);
    },
    text: {
      onMouseOver: (event: MouseEvent) => {
        const ids = idsAt(event.target);
        if (ids === null) return;
        stay();
        const place = (event.target as Element).closest<HTMLElement>("[data-problems]");
        const row = place?.closest<HTMLElement>("[data-line], td, th, li, p, h1, h2, h3, h4, h5, h6, pre");
        if (place && row && hovered?.ids.join() !== ids.join()) setHovered({ ids, row, place });
      },
      onMouseOut: (event: MouseEvent) => {
        if (idsAt(event.target) === null) return;
        stay();
        leaving.current = window.setTimeout(() => setHovered(null), LEAVE_MS);
      },
      onScroll: hide,
      onClick: (event: MouseEvent) => {
        const ids = idsAt(event.target);
        if (ids === null) return;
        hide();
        toggle(ids);
      },
      onKeyDown: (event: KeyboardEvent) => {
        const ids = event.key === "Enter" || event.key === " " ? idsAt(event.target) : null;
        if (ids === null) return;
        event.preventDefault();
        hide();
        toggle(ids);
      },
    },
  };
}

export type Hover = ReturnType<typeof useHover>;

export function FloatingCards({ hover, problems }: { hover: Hover; problems: Problems }) {
  const float = useRef<HTMLDivElement>(null);
  const { hovered } = hover;
  const ids = hovered === null ? [] : hovered.ids.filter((id) => !problems.open.has(id) && problems.problems[id]);

  useLayoutEffect(() => {
    const own = float.current;
    const modal = own?.closest(".modal");
    if (!own || !modal || hovered === null) return;
    const row = hovered.row.getBoundingClientRect();
    /* A page of a PDF, or a list item with a list inside, runs far past the hovered line. */
    const long = hovered.row.matches("pre, li");
    const line = long ? hovered.place.getBoundingClientRect() : row;
    const window = modal.getBoundingClientRect();
    const style = getComputedStyle(hovered.row);
    const lined = hovered.row.dataset.line !== undefined;
    const [left, right, padding] = lined
      ? [60, 16, 0]
      : [style.paddingLeft, style.paddingRight, style.paddingBottom].map((size) => parseFloat(size) || 0);
    own.style.left = `${row.left - window.left - modal.clientLeft + left}px`;
    own.style.width = `${row.width - left - right}px`;
    const under = line.bottom - window.top - modal.clientTop - (long ? 0 : padding);
    const fits = under + own.offsetHeight <= window.height - CARD_GAP;
    own.classList.toggle("problem-float--above", !fits);
    own.style.top = `${fits ? under : Math.max(0, line.top - window.top - modal.clientTop - own.offsetHeight)}px`;
    /* The cards pointed their corners before they were moved here. */
    own.querySelectorAll<HTMLElement>("[data-card]").forEach(pointCorner);
  });

  if (ids.length === 0) return null;
  return (
    <div
      ref={float}
      className="problem-float"
      onMouseEnter={hover.stay}
      onMouseLeave={hover.leave}
      onClick={() => {
        hover.hide();
        hover.toggle(ids);
      }}
    >
      {ids.map((id) => (
        <ProblemCard key={id} id={id} problem={problems.problems[id]} onFold={hover.hide} />
      ))}
    </div>
  );
}

function noteText(note: ProblemNote): string {
  switch (note.kind) {
    case "too_large":
      return "Файл слишком большой: синтаксис не проверялся.";
    case "script_only":
      return "Шаблон не проверяется — только код внутри <script>.";
    case "report_unreadable":
      return `Несоответствия не показаны. ${note.reason}`;
  }
}

function lineName(spot: FileProblem["spot"]): string {
  if (spot === null) return "без строки";
  return spot.page === null ? `строка ${spot.line}` : `стр. ${spot.page}`;
}

/** Every problem of the file under its text, narrowed by source; a click leads to its place. */
export function ProblemsPanel({ problems, onGo }: { problems: Problems; onGo: (id: number) => void }) {
  const { looked, listed, filter, open } = problems;
  const count = (of: Filter) => problems.problems.filter((problem) => of === "all" || problem.source === of).length;
  return (
    <section aria-label="Проблемы" className="problems">
      <div className="problems-head">
        <h2>Проблемы</h2>
        {looked.state === "found" &&
          FILTERS.map(([name, label]) => (
            <button key={name} type="button" aria-pressed={filter === name} onClick={() => problems.narrow(name)}>
              {label} {count(name)}
            </button>
          ))}
      </div>
      <div className="problems-body">
        {looked.state === "looking" && <p role="status">Ищу проблемы…</p>}
        {looked.state === "stale" && <p role="status">Файл изменился — откройте его заново.</p>}
        {looked.state === "failed" && <p role="alert">Проблемы не проверены: {looked.message}</p>}
        {looked.state === "found" && listed.length === 0 && <p role="status">Проблем не найдено</p>}
        {listed.length > 0 && (
          <ul>
            {listed.map((id) => {
              const problem = problems.problems[id];
              const line = lineName(problem.spot);
              const row = (
                <>
                  <span aria-hidden="true" className={`problem-dot problem-dot--${problem.severity}`} />
                  <span>
                    <b>{problem.title}:</b> {problem.text} <span className="problem-source">{SOURCE_LABELS[problem.source]}</span>
                  </span>
                  <span className="problem-at">{line}</span>
                </>
              );
              return (
                <li key={id}>
                  {problem.spot === null ? (
                    <div className="problems-row">{row}</div>
                  ) : (
                    <button
                      type="button"
                      className={open.has(id) ? "problems-row problems-row--open" : "problems-row"}
                      onClick={() => onGo(id)}
                    >
                      {row}
                    </button>
                  )}
                </li>
              );
            })}
          </ul>
        )}
        {looked.state === "found" && looked.notes.map((note) => <p key={note.kind}>{noteText(note)}</p>)}
      </div>
    </section>
  );
}
