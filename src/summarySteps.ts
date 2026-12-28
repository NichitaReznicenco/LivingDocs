import type { List, ListItem, Nodes } from "mdast";

import { sectionsOf } from "./documentSections";
import { outlined, parseMarkdown } from "./markdown";

/**
 * A step of «Что дальше»: what to do and why, both Markdown; without a title it is the text as it was written. `under` is
 * the subheading that stands over the step, with its text.
 */
export type SummaryStep = { title: string | null; why: string; under?: string };

/** Another section of the summary; `count` is the number of its points, null when it is no list. */
export type SummarySection = { heading: string; text: string; count: number | null };

/** «Что дальше» whole: what stands over its steps, the steps, and the subsections under them. */
type NextParts = { intro: string; steps: SummaryStep[]; rest: string };

export type SummaryParts = NextParts & { sections: SummarySection[] };

const NEXT = "Что дальше";
const FIRST = "Что расходится";
const SECTION_LEVEL = 2;

const BOLD_START = /^\*\*([^*]+)\*\*[\s.:—–-]*/;
/** A sentence ends at a mark with a space after it, so neither «1.5» nor «discount.ts» ends one. */
const SENTENCE = /^([\s\S]*?)[.!?…]+(?:\s+|$)/;
const ENDING = /[\s.:]+$/;

/**
 * The summary's file cut for its panel: «Что дальше» with its steps, and the other sections, mismatches first. Null for a
 * text with no «Что дальше».
 */
export function summaryParts(text: string): SummaryParts | null {
  const sections: { heading: string; text: string }[] = [];
  for (const { heading, text: whole } of sectionsOf(text)) {
    const body = whole.slice(whole.indexOf("\n") + 1);
    const last = sections[sections.length - 1];
    if (heading?.level === SECTION_LEVEL) sections.push({ heading: heading.text, text: body });
    else if (heading !== null && heading.level > SECTION_LEVEL && last !== undefined) last.text += whole;
  }
  for (const section of sections) section.text = movedBack(section.text);
  const next = sections.find(({ heading }) => heading === NEXT);
  if (next === undefined) return null;
  const others = sections.filter((section) => section !== next).map((section) => ({ ...section, count: pointsOf(section.text) }));
  return {
    ...nextOf(next.text),
    sections: [...others.filter(({ heading }) => heading === FIRST), ...others.filter(({ heading }) => heading !== FIRST)],
  };
}

function listOf(text: string, ordered: boolean): List | undefined {
  return parseMarkdown(text).children.find((node): node is List => node.type === "list" && (node.ordered === true) === ordered);
}

function pointsOf(text: string): number | null {
  return (listOf(text, false) ?? listOf(text, true))?.children.length ?? null;
}

/**
 * The section cut into parts that together give all of it. A step is an item of a numbered list with all that stands
 * between it and the next one: Markdown ends a list at any text without an indent, so the steps may come as several
 * lists. A subheading after the steps starts the subsections, unless the list under it goes on with the numbers. A
 * section without a numbered list, as in summaries made before steps were asked for, is one step.
 */
function nextOf(text: string): NextParts {
  /** `from` is where the step begins in `text`, a subheading over it included; `item` stands in `source`, which begins at `base`. */
  const found: { item: ListItem; source: string; base: number; from: number }[] = [];
  let number = 1;
  let subheading: number | null = null;
  let source = text;
  let base = 0;
  let nodes = parseMarkdown(source).children;
  for (let index = 0; index < nodes.length; index++) {
    const node = nodes[index];
    if (found.length > 0 && subheading === null && outlined(node, source)) subheading = base + startOf(node);
    if (found.length > 0 && node.type === "paragraph") {
      const hidden = stepInside(source.slice(startOf(node), endOf(node)), number);
      const cut = hidden === null ? 0 : startOf(node) + hidden;
      /** Parsed apart only when that moves on: a line still text at the start of `source` is no step, whatever its number. */
      if (cut > 0) {
        base += cut;
        source = text.slice(base);
        nodes = parseMarkdown(source).children;
        index = -1;
      }
    }
    if (node.type !== "list" || node.ordered !== true) continue;
    if (subheading !== null && node.start !== number) break;
    for (const item of node.children) {
      found.push({ item, source, base, from: subheading ?? base + startOf(item) });
      subheading = null;
    }
    number = (node.start ?? 1) + node.children.length;
  }
  if (found.length === 0) return { intro: "", steps: [{ title: null, why: text }], rest: "" };
  const stepsEnd = subheading ?? text.length;
  return {
    intro: movedBack(text.slice(0, found[0].from)),
    steps: found.map(({ item, source, base, from }, index) => {
      const under = movedBack(text.slice(from, base + startOf(item)));
      return { ...stepOf(item, (found[index + 1]?.from ?? stepsEnd) - base, source), ...(under !== "" && { under }) };
    }),
    rest: movedBack(text.slice(stepsEnd)),
  };
}

/**
 * Where in a paragraph the line of step `number` begins. Right under a line of text, and after a code block set in by
 * spaces, the parser takes only «1.» for a list and any other number for text, so such a step is parsed apart.
 */
function stepInside(paragraph: string, number: number): number | null {
  return new RegExp(`^ {0,3}${number}[.)][ \\t]`, "m").exec(paragraph)?.index ?? null;
}

/** `text` without the blank lines around it, its lines moved back by the first one's indent, so they stay side by side. */
function movedBack(text: string): string {
  const lines = text.replace(/^(?:[ \t]*\r?\n)+/, "").trimEnd();
  const indent = /^[ \t]*/.exec(lines)![0].length;
  return indent === 0 ? lines : lines.replace(new RegExp(`^[ \\t]{1,${indent}}`, "gm"), "");
}

const startOf = (node: Nodes) => node.position?.start.offset ?? 0;
const endOf = (node: Nodes) => node.position?.end.offset ?? 0;

/** The step of `item` and of the text after it up to `end`: the item's first paragraph says what to do, the rest why. */
function stepOf(item: ListItem, end: number, text: string): SummaryStep {
  const first = item.children[0];
  const after = text.slice(endOf(item), end);
  if (first === undefined) return { title: null, why: movedBack(after) };
  const nested = new RegExp(`^(?: {1,${(first.position?.start.column ?? 2) - 1}}|\\t)`, "gm");
  const own = (from: number, to: number) => text.slice(from, to).replace(nested, "");
  if (first.type !== "paragraph") return { title: null, why: movedBack(own(startOf(first), endOf(item)) + after) };
  const words = own(startOf(first), endOf(first));
  const [all, title] = BOLD_START.exec(words) ?? SENTENCE.exec(words) ?? [words, words];
  return { title: title.replace(ENDING, ""), why: movedBack(words.slice(all.length) + own(endOf(first), endOf(item)) + after) };
}
