import { createContext, ReactNode, useContext } from "react";

/** A range of the file's text to mark, in string offsets: a footnote's quote, or the place of problems so numbered. */
export type Mark = { start: number; end: number; problem?: number };

/** What the marks over one letter come to: whether it is quoted, and the places of problems it is in. */
export type Lit = { quoted: boolean; problems: number[] };

export function litAt(marks: Mark[], at: number): Lit {
  const over = marks.filter((mark) => mark.start <= at && mark.end > at);
  return {
    quoted: over.some((mark) => mark.problem === undefined),
    problems: [...new Set(over.flatMap((mark) => (mark.problem === undefined ? [] : [mark.problem])))],
  };
}

export const sameLit = (one: Lit, other: Lit) =>
  one.quoted === other.quoted && one.problems.join() === other.problems.join();

/** Where an offset of a text stands once the text is edited: kept before what is typed right at it (-1) or after it (1). */
export type Shift = (offset: number, side: 1 | -1) => number;

/** The range on the same words of the edited text; empty when the words are gone. */
export function shifted<Range extends { start: number; end: number }>(range: Range, shift: Shift): Range {
  const start = shift(range.start, 1);
  return { ...range, start, end: Math.max(start, shift(range.end, -1)) };
}

/** The marked stretches of the text from top to bottom, cut where a mark begins or ends, each with what it is under. */
export function litRuns(marks: Mark[]): { from: number; to: number; lit: Lit }[] {
  const edges = [...new Set(marks.flatMap(({ start, end }) => [start, end]))].sort((one, other) => one - other);
  return edges.slice(0, -1).flatMap((from, index) => {
    const lit = litAt(marks, from);
    return lit.quoted || lit.problems.length > 0 ? [{ from, to: edges[index + 1], lit }] : [];
  });
}

/** How a place of problems is shown: what it is called and how bad it is. */
export type PlaceLook = { title: string; error: boolean };

/**
 * The places the marks are numbered by, which of them have their cards open, the one the window stands at and the other
 * places of the problem it tells there.
 */
export type PlacesShown = { looks: PlaceLook[]; open: ReadonlySet<number>; at: number | null; kin: ReadonlySet<number> };

export const ProblemsContext = createContext<PlacesShown>({ looks: [], open: new Set(), at: null, kin: new Set() });

/**
 * A run of text under the same marks. A problem's place is cut into runs by lines and inline markup: only its first one,
 * told by `seen`, is a button to the keyboard and a screen reader; the pointer works on them all.
 */
export function litRun(run: ReactNode, text: string, lit: Lit, key: number, seen: Set<number>): ReactNode {
  if (lit.problems.length === 0) return lit.quoted ? <mark key={key}>{run}</mark> : run;
  const first = lit.problems.some((id) => !seen.has(id));
  lit.problems.forEach((id) => seen.add(id));
  const place = (
    <ProblemPlace key={key} ids={lit.problems} name={first ? text.trim() : null}>
      {run}
    </ProblemPlace>
  );
  return lit.quoted ? <mark key={key}>{place}</mark> : place;
}

/** The classes of a stretch that is a place of the problems `ids`: how bad they are, and whether the window stands there. */
export function placeClass(ids: number[], { looks, at, kin }: PlacesShown): string {
  const tone = ids.some((id) => looks[id]?.error) ? "error" : "warning";
  const state = at !== null && ids.includes(at) ? " problem--at" : ids.some((id) => kin.has(id)) ? " problem--kin" : "";
  return `problem problem--${tone}${state}`;
}

function ProblemPlace({ ids, name, children }: { ids: number[]; name: string | null; children: ReactNode }) {
  const shown = useContext(ProblemsContext);
  const here = ids.map((id) => shown.looks[id]).filter(Boolean);
  const isOpen = ids.some((id) => shown.open.has(id));
  const isAt = shown.at !== null && ids.includes(shown.at);
  const button =
    name === null
      ? {}
      : {
          role: "button",
          tabIndex: 0,
          "aria-expanded": isOpen,
          "aria-current": isAt ? ("true" as const) : undefined,
          "aria-label": `${here.map((place) => place.title).join(", ")}: «${name}»`,
        };
  return (
    <span
      className={placeClass(ids, shown)}
      data-problems={ids.join(" ")}
      {...button}
    >
      {children}
    </span>
  );
}
