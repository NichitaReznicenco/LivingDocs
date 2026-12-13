import { headingsOf } from "./MarkdownText";

/** A piece of a document as it lies in the file: a heading `#`–`###` and the text up to the next such heading. */
export type Section = {
  /** Null for the text before the first heading, «Вступление». */
  heading: { level: number; text: string } | null;
  /** The section's own source text, its line ends kept, so the sections joined give back the file. */
  text: string;
  /** Where the section starts in the file's text. */
  start: number;
};

/** Headings deeper than this stay inside the section above them. */
export const DEEPEST_SECTION = 3;

/**
 * The file cut at its headings `#`–`###`, found as the view finds them (so `#` in a code block, a quote or a table is
 * none), from the source text itself: the sections joined give back the file byte for byte.
 */
export function sectionsOf(text: string): Section[] {
  if (text === "") return [];
  const lineStarts: number[] = [];
  let offset = 0;
  for (const line of text.split(/(?<=\n)/)) {
    lineStarts.push(offset);
    offset += line.length;
  }
  const cuts: Pick<Section, "heading" | "start">[] = headingsOf(text)
    .filter((heading) => heading.level <= DEEPEST_SECTION)
    .map((heading) => ({ heading: { level: heading.level, text: heading.text }, start: lineStarts[heading.line] }));
  if (cuts.length === 0 || cuts[0].start > 0) cuts.unshift({ heading: null, start: 0 });
  return cuts.map((cut, index) => {
    const end = index + 1 < cuts.length ? cuts[index + 1].start : text.length;
    return { ...cut, text: text.slice(cut.start, end) };
  });
}

/**
 * For each section of `draft`, whether it is edited: whether no section of `disk` with the same text stands against it
 * in the longest run of sections both texts share in order. So a section split or merged by an edited heading is
 * marked as the new text has it, and a section the same as another one is matched by its place.
 */
export function editedSections(disk: string, draft: string): boolean[] {
  const before = sectionsOf(disk).map((section) => section.text);
  const after = sectionsOf(draft).map((section) => section.text);
  const common = Array.from({ length: before.length + 1 }, () => new Array<number>(after.length + 1).fill(0));
  for (let i = before.length - 1; i >= 0; i--) {
    for (let j = after.length - 1; j >= 0; j--) {
      common[i][j] = before[i] === after[j] ? common[i + 1][j + 1] + 1 : Math.max(common[i + 1][j], common[i][j + 1]);
    }
  }
  const edited = after.map(() => true);
  for (let i = 0, j = 0; i < before.length && j < after.length; ) {
    if (before[i] === after[j]) {
      edited[j] = false;
      i++;
      j++;
    } else if (common[i + 1][j] >= common[i][j + 1]) i++;
    else j++;
  }
  return edited;
}
