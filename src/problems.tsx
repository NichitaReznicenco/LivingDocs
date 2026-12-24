import { KeyboardEvent, RefObject, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";

import { errorMessage, FileProblem, fileProblems, FileProblems, ProblemNote, ProblemSide, ProblemSpot } from "./api";
import { Mark, PlacesShown, Shift, shifted } from "./marks";
import { linksOf } from "./markdown";
import { byLayer, counted, MismatchAgainst, MismatchCard, MismatchSides, QuotedLine, Told } from "./mismatch";

type Source = FileProblem["source"];
const SOURCES: [Source, string][] = [
  ["analysis", "Сверка"],
  ["syntax", "Синтаксис"],
  ["link", "Ссылки"],
];
const SEVERAL_KINDS = "Несоответствия";

type Filter = "all" | Source;

/** The pointer crosses a gap between a place and its card: the card waits for it this long. */
const LEAVE_MS = 160;
/** The gap between a line and the card under it, as `.problem-card` has it in the text. */
const CARD_GAP = 8;
/** The pause after typing before the text is checked again. */
const CHECK_PAUSE_MS = 300;

type Looked =
  | { state: "looking" }
  | { state: "failed"; message: string }
  | { state: "stale" }
  /** `text` is what the spots are counted in; `moved` tells they were moved in it with what was typed since the answer. */
  | { state: "found"; problems: FileProblem[]; notes: ProblemNote[]; text: string; moved: boolean };

/**
 * What to look for problems in: a file of the project at `root`, its text as the window shows it; `typed` when that text
 * is the window's own, which the disk need not have.
 */
export type Subject = { root: string; path: string; page: number | null; text: string; typed: boolean; markdown: boolean };

const NOTHING = { root: null, path: "", page: null, text: "", typed: false, markdown: false };
const NONE: FileProblem[] = [];

/** A place of the file with the numbers of the problems it is a place of: mismatches of one line share it. */
type Place = { ids: number[]; spots: ProblemSpot[] };

/** Where the window stands: at a problem, and at one of its places unless it has none. */
type Current = { problem: number; place: number | null };

function lookedUp(answer: FileProblems, text: string): Looked {
  if (answer.text !== text) return { state: "stale" };
  return { state: "found", problems: answer.problems, notes: answer.notes, text, moved: false };
}

/** The numbers of the problems `filter` lets through, in the order of the list: source by source, each from top to bottom. */
const listedOf = (problems: FileProblem[], filter: Filter) =>
  SOURCES.filter(([source]) => filter === "all" || filter === source).flatMap(([source]) =>
    problems.flatMap((problem, id) => (problem.source === source ? [id] : [])),
  );

/** The places of the listed problems, from top to bottom. */
function placesOf(problems: FileProblem[], listed: number[]): Place[] {
  const places: Place[] = [];
  const shared = new Map<string, Place>();
  for (const id of listed) {
    for (const spot of problems[id].spots) {
      const line = problems[id].source === "analysis" ? `${spot.page}:${spot.line}` : null;
      const known = line === null ? undefined : shared.get(line);
      if (known) {
        if (!known.ids.includes(id)) known.ids.push(id);
        if (!known.spots.some(({ from, to }) => from === spot.from && to === spot.to)) known.spots.push(spot);
        continue;
      }
      const place = { ids: [id], spots: [spot] };
      places.push(place);
      if (line !== null) shared.set(line, place);
    }
  }
  return places.sort((one, other) => one.spots[0].from - other.spots[0].from);
}

const tellSame = (one: FileProblem, other: FileProblem) =>
  one.source === other.source && one.title === other.title && one.text === other.text;

/** What the card of a place is called: the kind of its problems, when they are of one. */
function titleOf(problems: FileProblem[]): string {
  return problems.every(({ title }) => title === problems[0].title) ? problems[0].title : SEVERAL_KINDS;
}

/**
 * The problems of the shown file, looked for once it is shown, which of them are listed and which one the window is at.
 * A text typed over is looked through again after a pause; until then the problems told stay, moved by `move` with the
 * words they are about, and an answer about a text typed over since is dropped. Of a text shown instead without `move`,
 * nothing is told until it is looked through.
 */
export function useProblems(subject: Subject | null) {
  const [kept, setLooked] = useState<Looked>({ state: "looking" });
  const [filter, setFilter] = useState<Filter>("all");
  const [open, setOpen] = useState<ReadonlySet<number>>(new Set());
  const [current, setCurrent] = useState<Current | null>(null);
  const { root, path, page, text, typed, markdown } = subject ?? NOTHING;
  const looked: Looked = kept.state === "found" && kept.text !== text ? { state: "looking" } : kept;
  const asked = useRef<string | null>(null);

  useEffect(() => {
    const file = root === null ? null : `${root}\u0000${path}\u0000${page}`;
    const again = file !== null && asked.current === file;
    asked.current = file;
    if (!again) {
      setLooked({ state: "looking" });
      setFilter("all");
      setOpen(new Set());
      setCurrent(null);
    }
    if (root === null) return;
    let live = true;
    const ask = () => {
      fileProblems(root, path, page, typed ? text : null, markdown ? linksOf(text) : [])
        .then((answer) => live && take.current(answer))
        .catch((failure) => live && setLooked({ state: "failed", message: errorMessage(failure) }));
    };
    const pause = again ? window.setTimeout(ask, CHECK_PAUSE_MS) : undefined;
    if (!again) ask();
    return () => {
      live = false;
      window.clearTimeout(pause);
    };
  }, [root, path, page, text, typed, markdown]);

  const problems = looked.state === "found" ? looked.problems : NONE;
  const listed = useMemo(() => listedOf(problems, filter), [problems, filter]);
  const places = useMemo(() => placesOf(problems, listed), [problems, listed]);
  const marks = useMemo<Mark[]>(
    () =>
      places.flatMap(({ spots }, place) =>
        spots.flatMap(({ from, to }) => (from < to ? [{ start: from, end: to, problem: place }] : [])),
      ),
    [places],
  );

  /** Takes the answer about `text`: a card stays open, and the window at its place, while its line still has that problem. */
  const take = useRef<(answer: FileProblems) => void>(() => {});
  take.current = (answer) => {
    const next = lookedUp(answer, text);
    const found = next.state === "found" ? next.problems : NONE;
    const still = found.some(({ source }) => filter === source) ? filter : "all";
    const now = placesOf(found, listedOf(found, still));
    const lineAt = (offset: number) => text.lastIndexOf("\n", offset - 1);
    const placeNow = (place: number) => {
      const was = places[place];
      return now.findIndex(
        ({ ids, spots }) =>
          was !== undefined &&
          lineAt(spots[0].from) === lineAt(was.spots[0].from) &&
          ids.some((id) => was.ids.some((told) => tellSame(found[id], problems[told]))),
      );
    };
    const standing = () => {
      const was = current === null ? undefined : problems[current.problem];
      if (current === null || was === undefined) return null;
      const place = current.place === null ? null : placeNow(current.place);
      const problem = found.findIndex((one, id) => tellSame(one, was) && (place === null || now[place]?.ids.includes(id)));
      return problem < 0 ? null : { problem, place };
    };
    setLooked(next);
    setFilter(still);
    setOpen(new Set([...open].map(placeNow).filter((place) => place >= 0)));
    setCurrent(standing());
  };
  const shown = useMemo<PlacesShown>(() => {
    const told = current?.problem;
    return {
      looks: places.map(({ ids }) => ({
        title: titleOf(ids.map((id) => problems[id])),
        error: ids.some((id) => problems[id].severity === "error"),
      })),
      open,
      at: current?.place ?? null,
      kin: new Set(places.flatMap(({ ids }, place) => (told !== undefined && ids.includes(told) ? [place] : []))),
    };
  }, [places, problems, open, current]);

  /** Stands at the problem, at `place` or its first one, the card there the only one open; gives that place. */
  function go(problem: number, place = places.findIndex(({ ids }) => ids.includes(problem))): number | null {
    const at = place < 0 ? null : place;
    setCurrent({ problem, place: at });
    setOpen(new Set(at === null ? [] : [at]));
    return at;
  }

  return {
    looked,
    /** Whether the text has been typed over since the problems shown were found, undone or not. */
    outdated: looked.state === "found" && looked.moved,
    /** Keeps the problems on their words once `from` is typed over into `typed`; those of another text are let go. */
    move: (from: string, typed: string, shift: Shift) =>
      setLooked((before) => {
        if (before.state !== "found") return before;
        if (before.text !== from) return { state: "looking" };
        const moved = (spot: ProblemSpot): ProblemSpot => {
          const { start, end } = shifted({ start: spot.from, end: spot.to }, shift);
          return { ...spot, from: start, to: end };
        };
        return { ...before, text: typed, moved: true, problems: before.problems.map((problem) => ({ ...problem, spots: problem.spots.map(moved) })) };
      }),
    problems,
    listed,
    places,
    marks,
    shown,
    filter,
    open,
    current,
    foldAll: () => setOpen(new Set()),
    narrow: (next: Filter) => {
      setFilter(next);
      setOpen(new Set());
      setCurrent(null);
    },
    go,
    /** Opens the cards of the places, or folds them when one is open; the window then stands at the last one. */
    toggle: (ids: number[]) => {
      const folding = ids.some((id) => open.has(id));
      const next = new Set(open);
      ids.forEach((id) => (folding ? next.delete(id) : next.add(id)));
      setOpen(next);
      const place = ids[ids.length - 1];
      const here = places[place]?.ids;
      if (folding || here === undefined) return;
      setCurrent({ problem: current !== null && here.includes(current.problem) ? current.problem : here[0], place });
    },
  };
}

export type Problems = ReturnType<typeof useProblems>;

/** The numbers of the places `target` is in, or null outside any. */
export function idsAt(target: EventTarget | null): number[] | null {
  const place = target instanceof Element ? target.closest<HTMLElement>("[data-problems]") : null;
  return place === null ? null : (place.dataset.problems ?? "").split(" ").map(Number);
}

/** The first element of the place `id`, in the page or in the editor, which lives in a shadow root. */
export function placeOf(within: Element | null, id: number): HTMLElement | null {
  const place = `[data-problems~="${id}"]`;
  return (
    within?.querySelector<HTMLElement>(place) ??
    within?.querySelector(".code-editor-host")?.shadowRoot?.querySelector<HTMLElement>(place) ??
    null
  );
}

const lineLabel = (side: ProblemSide) => (side.page === null ? String(side.line) : `стр. ${side.page}`);

/** From top to bottom, as the lines of one file read. */
const inOrder = (sides: ProblemSide[]) => [...sides].sort((one, other) => (one.page ?? 0) - (other.page ?? 0) || one.line - other.line);

/** Points the card's corner at the place it tells of. */
function pointCorner(card: HTMLElement | null) {
  const place = placeOf(card?.closest(".modal") ?? null, Number(card?.dataset.card))?.getClientRects()[0];
  if (!card || !place) return;
  const box = card.getBoundingClientRect();
  const at = place.left + Math.min(place.width / 2, 60) - box.left - 7;
  card.style.setProperty("--corner", `${Math.max(14, Math.min(at, box.width - 28))}px`);
}

/**
 * Why a place is underlined: the same card in the text under its line and floating over it. Several mismatches of the
 * place are told on one card, their places in its layer quoted once above them; `current` is the one the window stands at.
 * With `onInsert`, a symbol the parser named is put right after the place by a button, unless the text has been typed over
 * since: the parser has not seen it yet.
 */
export function PlaceCard({
  id,
  problems,
  onFold,
  onInsert,
}: {
  id: number;
  problems: Problems;
  onFold: () => void;
  onInsert?: (offset: number, symbol: string) => void;
}) {
  const card = useRef<HTMLDivElement>(null);
  const place = problems.places[id];
  const told = place.ids.map((problem) => problems.problems[problem]);

  useLayoutEffect(() => pointCorner(card.current));

  const isHere = (side: ProblemSide) =>
    side.found &&
    side.path === told[0].sides[0]?.path && place.spots.some((spot) => spot.page === side.page && spot.line === side.line);
  const lines = (sides: ProblemSide[]) =>
    inOrder(sides).map((side, index) => (
      <QuotedLine key={index} label={lineLabel(side)} layer={side.layer} quote={side.quote} now={isHere(side)} />
    ));
  const frame = { cardRef: card, id, onFold, title: titleOf(told) };

  if (told.length === 1) {
    const [problem] = told;
    return (
      <MismatchCard {...frame} tone={problem.severity}>
        <p>
          <Told text={problem.text} />
        </p>
        {problem.sides.length > 0 && <MismatchSides groups={byLayer(problem.sides)} render={lines} />}
        {problem.missing !== null && onInsert === undefined && (
          <p className="problem-missing">
            Не хватает <kbd>{problem.missing}</kbd>
          </p>
        )}
        {problem.missing !== null && onInsert !== undefined && (
          <p className="problem-missing">
            <button
              type="button"
              className="button-quiet problem-insert"
              disabled={problems.outdated}
              onClick={(event) => {
                event.stopPropagation();
                onInsert(problem.spots[0].to, problem.missing!);
              }}
            >
              Вставить <kbd>{problem.missing}</kbd>
            </button>
          </p>
        )}
      </MismatchCard>
    );
  }

  /** The places of this layer in all the mismatches, each once: named on every one of them, they would repeat. */
  const layer = told[0].sides[0].layer;
  const own = told.flatMap(({ sides }) => sides.filter((side) => side.layer === layer));
  const same = (one: ProblemSide, other: ProblemSide) =>
    one.path === other.path && one.page === other.page && one.line === other.line && one.quote === other.quote;
  const quoted = own.filter((side, index) => own.findIndex((other) => same(side, other)) === index);
  const oneKind = told.every(({ title }) => title === told[0].title);
  return (
    <MismatchCard {...frame} aside={counted(told.length, ["расхождение", "расхождения", "расхождений"])}>
      <MismatchSides groups={byLayer(quoted)} render={lines} />
      <ul className="problem-list">
        {told.map((problem, index) => (
          <MismatchAgainst
            key={place.ids[index]}
            title={oneKind ? null : problem.title}
            text={problem.text}
            groups={byLayer(problem.sides.filter((side) => side.layer !== layer))}
            render={lines}
            current={problems.current?.problem === place.ids[index]}
          />
        ))}
      </ul>
    </MismatchCard>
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
      onMouseOver: (event: { target: EventTarget | null }) => {
        const ids = idsAt(event.target);
        if (ids === null) return;
        stay();
        const place = (event.target as Element).closest<HTMLElement>("[data-problems]");
        const row = place?.closest<HTMLElement>("[data-line], .cm-line, td, th, li, p, h1, h2, h3, h4, h5, h6, pre");
        if (place && row && hovered?.ids.join() !== ids.join()) setHovered({ ids, row, place });
      },
      onMouseOut: (event: { target: EventTarget | null }) => {
        if (idsAt(event.target) === null) return;
        stay();
        leaving.current = window.setTimeout(() => setHovered(null), LEAVE_MS);
      },
      onScroll: hide,
      onClick: (event: { target: EventTarget | null }) => {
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

export function FloatingCards({
  hover,
  problems,
  onInsert,
}: {
  hover: Hover;
  problems: Problems;
  onInsert?: (offset: number, symbol: string) => void;
}) {
  const float = useRef<HTMLDivElement>(null);
  const { hovered } = hover;
  const ids = hovered === null ? [] : hovered.ids.filter((id) => !problems.open.has(id) && problems.places[id]);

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
        <PlaceCard key={id} id={id} problems={problems} onFold={hover.hide} onInsert={onInsert} />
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

/** "строка 21", "строки 20, 21", "стр. 2", or "без строки". */
function lineNames({ spots }: FileProblem): string {
  if (spots.length === 0) return "без строки";
  if (spots[0].page !== null) return `стр. ${[...new Set(spots.map(({ page }) => page))].join(", ")}`;
  const lines = [...new Set(spots.map(({ line }) => line))];
  return `${lines.length === 1 ? "строка" : "строки"} ${lines.join(", ")}`;
}

/** A problem in one line: a mismatch by what it says, any other with its title, which its text leans on. */
function toldInLine({ source, spots, title, text }: FileProblem): string {
  return source === "analysis" && spots.length > 0 ? text : `${title}. ${text}`;
}

/** Every problem of the file, source by source, narrowed to one when there are several; a click leads to its place. */
export function ProblemsList({ problems, onGo }: { problems: Problems; onGo: (id: number) => void }) {
  const { filter, listed, current } = problems;
  const count = (source: Source) => problems.problems.filter((problem) => problem.source === source).length;
  const present = SOURCES.filter(([source]) => count(source) > 0);
  return (
    <div role="group" aria-label="Список проблем" className="problems-list">
      {present.length > 1 && (
        <div className="problems-filter">
          {[["all", "Все"] as const, ...present].map(([name, label]) => (
            <button key={name} type="button" aria-pressed={filter === name} onClick={() => problems.narrow(name)}>
              {label} {name === "all" ? problems.problems.length : count(name)}
            </button>
          ))}
        </div>
      )}
      {present
        .filter(([source]) => filter === "all" || filter === source)
        .map(([source, label]) => (
          <section key={source} aria-label={label}>
            <h3>{label}</h3>
            <ul>
              {listed
                .filter((id) => problems.problems[id].source === source)
                .map((id) => (
                  <li key={id}>
                    <button type="button" className="problems-row" aria-current={current?.problem === id ? "true" : undefined} onClick={() => onGo(id)}>
                      <span aria-hidden="true" className={`problem-dot problem-dot--${problems.problems[id].severity}`} />
                      <span>
                        <Told text={toldInLine(problems.problems[id])} />
                      </span>
                      <span className="problems-where">{lineNames(problems.problems[id])}</span>
                    </button>
                  </li>
                ))}
            </ul>
          </section>
        ))}
    </div>
  );
}

/**
 * Under the file: the problem the window stands at, the first until one is chosen, and the way to the others. A file
 * being edited is told to be too large above its text, not here again.
 */
export function ProblemsLine({ problems, editing, onGo }: { problems: Problems; editing: boolean; onGo: (id: number) => void }) {
  const { looked, listed, current } = problems;
  const at = current === null ? 0 : listed.indexOf(current.problem);
  const shown = problems.problems[listed[at]];
  const step = (by: 1 | -1) => onGo(listed[current === null ? (by > 0 ? 0 : listed.length - 1) : (at + by + listed.length) % listed.length]);
  return (
    <section aria-label="Проблемы" className="problems">
      {looked.state === "looking" && <p role="status">Ищу проблемы…</p>}
      {looked.state === "stale" && <p role="status">Файл изменился — откройте его заново.</p>}
      {looked.state === "failed" && <p role="alert">Проблемы не проверены: {looked.message}</p>}
      {looked.state === "found" &&
        looked.notes.map((note) => (editing && note.kind === "too_large" ? null : <p key={note.kind}>{noteText(note)}</p>))}
      {looked.state === "found" && shown === undefined && <p role="status">Проблем не найдено</p>}
      {shown !== undefined && (
        <div className="problems-line">
          <button type="button" className="problems-step" aria-label="Предыдущая проблема" onClick={() => step(-1)}>
            ↑
          </button>
          <button type="button" className="problems-step" aria-label="Следующая проблема" onClick={() => step(1)}>
            ↓
          </button>
          <span aria-hidden="true" className={`problem-dot problem-dot--${shown.severity}`} />
          <button type="button" className="problems-told" title={toldInLine(shown)} onClick={() => onGo(listed[at])}>
            <Told text={toldInLine(shown)} />
          </button>
          <span className="problems-where">
            {lineNames(shown)} · {at + 1} из {listed.length}
          </span>
        </div>
      )}
    </section>
  );
}

/**
 * Where in the file the problems are: a mark beside the scroll bar for each place, as far down as its text is. `topOf`
 * tells where a place is on the screen when the text draws only the lines in sight, as the editor does.
 */
export function ProblemTicks({
  problems,
  text,
  topOf,
  onGo,
}: {
  problems: Problems;
  text: RefObject<HTMLElement | null>;
  topOf?: (place: number) => number;
  onGo: (place: number) => void;
}) {
  const own = useRef<HTMLElement>(null);
  const { places, current } = problems;

  /* An opened card moves the text under it and the highlighter redraws it, so the marks are placed by the text itself. */
  useLayoutEffect(() => {
    const box = text.current;
    if (!box) return;
    const put = () => {
      const top = box.getBoundingClientRect().top - box.scrollTop;
      own.current?.querySelectorAll<HTMLElement>("[data-tick]").forEach((tick) => {
        const id = Number(tick.dataset.tick);
        const place = topOf ? topOf(id) : placeOf(box, id)?.getClientRects()[0]?.top;
        if (place !== undefined && box.scrollHeight > 0) tick.style.top = `${((place - top) / box.scrollHeight) * 100}%`;
      });
    };
    put();
    if (typeof ResizeObserver === "undefined") return;
    const sizes = new ResizeObserver(put);
    sizes.observe(box);
    if (box.firstElementChild) sizes.observe(box.firstElementChild);
    return () => sizes.disconnect();
  });

  if (places.length === 0) return null;
  return (
    <nav ref={own} aria-label="Места проблем" className="problem-ticks">
      {places.map(({ spots: [spot] }, id) => {
        const name = spot.page === null ? `Строка ${spot.line}` : `Стр. ${spot.page}`;
        return (
          <button
            key={id}
            type="button"
            data-tick={id}
            className={`problem-tick problem-tick--${problems.shown.looks[id].error ? "error" : "warning"}`}
            aria-label={name}
            title={name}
            aria-current={current?.place === id ? "true" : undefined}
            onClick={() => onGo(id)}
          />
        );
      })}
    </nav>
  );
}
