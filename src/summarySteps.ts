import type { List, ListItem } from "mdast";

import { sectionsOf } from "./documentSections";
import { parseMarkdown } from "./markdown";

/** A step of «Что дальше»: what to do and why, both Markdown; without a title it is the section as it was written. */
export type SummaryStep = { title: string | null; why: string };

/** Another section of the summary; `count` is the number of its points, null when it is no list. */
export type SummarySection = { heading: string; text: string; count: number | null };

export type SummaryParts = { steps: SummaryStep[]; sections: SummarySection[] };

const NEXT = "Что дальше";
const FIRST = "Что расходится";
const SECTION_LEVEL = 2;

const BOLD_START = /^\*\*([^*]+)\*\*[\s.:—–-]*/;
/** A sentence ends at a mark with a space after it, so neither «1.5» nor «discount.ts» ends one. */
const SENTENCE = /^([\s\S]*?)[.!?…]+(?:\s+|$)/;
const ENDING = /[\s.:]+$/;

/**
 * The summary's file cut for its panel: the steps of «Что дальше», one for each item of its numbered list, and the other
 * sections, mismatches first. A section without such a list, as in summaries made before steps were asked for, is one
 * step. Null for a text with no «Что дальше».
 */
export function summaryParts(text: string): SummaryParts | null {
  const sections: { heading: string; text: string }[] = [];
  for (const { heading, text: whole } of sectionsOf(text)) {
    const body = whole.slice(whole.indexOf("\n") + 1);
    const last = sections[sections.length - 1];
    if (heading?.level === SECTION_LEVEL) sections.push({ heading: heading.text, text: body });
    else if (heading !== null && heading.level > SECTION_LEVEL && last !== undefined) last.text += whole;
  }
  for (const section of sections) section.text = section.text.trim();
  const next = sections.find(({ heading }) => heading === NEXT);
  if (next === undefined) return null;
  const others = sections.filter((section) => section !== next).map((section) => ({ ...section, count: pointsOf(section.text) }));
  return {
    steps: stepsOf(next.text),
    sections: [...others.filter(({ heading }) => heading === FIRST), ...others.filter(({ heading }) => heading !== FIRST)],
  };
}

function listOf(text: string, ordered: boolean): List | undefined {
  return parseMarkdown(text).children.find((node): node is List => node.type === "list" && (node.ordered === true) === ordered);
}

function pointsOf(text: string): number | null {
  return (listOf(text, false) ?? listOf(text, true))?.children.length ?? null;
}

function stepsOf(text: string): SummaryStep[] {
  const list = listOf(text, true);
  return list === undefined ? [{ title: null, why: text }] : list.children.map((item) => stepOf(itemText(item, text)));
}

/** The item's own source without its number, its nested lines moved back by the number's width. */
function itemText(item: ListItem, text: string): string {
  const from = item.children[0]?.position?.start;
  const to = item.position?.end.offset;
  if (from?.offset === undefined || to === undefined) return "";
  const indent = new RegExp(`^ {1,${from.column - 1}}`, "gm");
  return text.slice(from.offset, to).replace(indent, "").trim();
}

function stepOf(item: string): SummaryStep {
  const found = BOLD_START.exec(item) ?? SENTENCE.exec(item);
  if (found === null) return { title: item, why: "" };
  return { title: found[1].replace(ENDING, ""), why: item.slice(found[0].length).trim() };
}
