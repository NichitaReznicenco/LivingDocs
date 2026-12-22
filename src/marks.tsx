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

function ProblemPlace({ ids, name, children }: { ids: number[]; name: string | null; children: ReactNode }) {
  const { looks, open, at, kin } = useContext(ProblemsContext);
  const here = ids.map((id) => looks[id]).filter(Boolean);
  const isOpen = ids.some((id) => open.has(id));
  const isAt = at !== null && ids.includes(at);
  const state = isAt ? " problem--at" : ids.some((id) => kin.has(id)) ? " problem--kin" : "";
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
      className={`problem problem--${here.some((place) => place.error) ? "error" : "warning"}${state}`}
      data-problems={ids.join(" ")}
      {...button}
    >
      {children}
    </span>
  );
}
