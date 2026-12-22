import { createContext, ReactNode, useContext } from "react";

import type { FileProblem } from "./api";

/** A range of the file's text to mark, in string offsets: a footnote's quote, or the place of the problem so numbered. */
export type Mark = { start: number; end: number; problem?: number };

/** What the marks over one letter come to: whether it is quoted, and the problems it is a place of. */
export type Lit = { quoted: boolean; problems: number[] };

export function litAt(marks: Mark[], at: number): Lit {
  const over = marks.filter((mark) => mark.start <= at && mark.end > at);
  return {
    quoted: over.some((mark) => mark.problem === undefined),
    problems: over.flatMap((mark) => (mark.problem === undefined ? [] : [mark.problem])),
  };
}

export const sameLit = (one: Lit, other: Lit) =>
  one.quoted === other.quoted && one.problems.join() === other.problems.join();

/** The problems the marks are numbered by, and which of them have their cards open. */
export const ProblemsContext = createContext<{ problems: FileProblem[]; open: ReadonlySet<number> }>({
  problems: [],
  open: new Set(),
});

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
  const { problems, open } = useContext(ProblemsContext);
  const here = ids.map((id) => problems[id]).filter(Boolean);
  const error = here.some((problem) => problem.severity === "error");
  const isOpen = ids.some((id) => open.has(id));
  const button =
    name === null
      ? {}
      : {
          role: "button",
          tabIndex: 0,
          "aria-expanded": isOpen,
          "aria-label": `${here.map((problem) => problem.title).join(", ")}: «${name}»`,
        };
  return (
    <span
      className={`problem problem--${error ? "error" : "warning"}${isOpen ? " problem--open" : ""}`}
      data-problems={ids.join(" ")}
      {...button}
    >
      {children}
    </span>
  );
}
