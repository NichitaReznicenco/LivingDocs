import { ReactNode } from "react";

import { DiffBlock } from "./api";
import { languageOf, useTokens } from "./highlight";
import { Mark } from "./marks";
import { Piece, piecesOf, withMarks } from "./sourceView";

/** "1 строка", "3 строки", "5 строк". */
export function lineCount(count: number): string {
  const tens = count % 100;
  const ones = count % 10;
  if (tens >= 11 && tens <= 14) return `${count} строк`;
  if (ones === 1) return `${count} строка`;
  if (ones >= 2 && ones <= 4) return `${count} строки`;
  return `${count} строк`;
}

type Kind = DiffBlock["kind"];

/** One line of the comparison: its numbers in the text before and after, where it stands in each, the words changed. */
type Row = { kind: Kind; old: number | null; new: number | null; text: string; at: number; words: Mark[] };

const SIGNS: Record<Kind, string> = { unchanged: " ", removed: "−", added: "+" };
const REGION_LABELS = { removed: "Удалено", added: "Добавлено" } as const;
/** Words, runs of spaces and single other characters: what a line's words are compared by. */
const WORD = /[\p{L}\p{N}_]+|\s+|[^\p{L}\p{N}_\s]/gu;
/** Past this many words a pair of lines is not compared word by word: the lines are lit whole. */
const MOST_WORDS = 400;

/**
 * The ranges of `before` and `after` that differ, word by word, from the longest run of words both share in order; none
 * when they share no word but spaces, so a line rewritten whole is not lit piece by piece.
 */
export function changedWords(before: string, after: string): { removed: Mark[]; added: Mark[] } {
  const none = { removed: [], added: [] };
  const a = before.match(WORD) ?? [];
  const b = after.match(WORD) ?? [];
  if (a.length > MOST_WORDS || b.length > MOST_WORDS) return none;
  const common = Array.from({ length: a.length + 1 }, () => new Array<number>(b.length + 1).fill(0));
  for (let i = a.length - 1; i >= 0; i--) {
    for (let j = b.length - 1; j >= 0; j--) {
      common[i][j] = a[i] === b[j] ? common[i + 1][j + 1] + 1 : Math.max(common[i + 1][j], common[i][j + 1]);
    }
  }
  const keptA = new Array<boolean>(a.length).fill(false);
  const keptB = new Array<boolean>(b.length).fill(false);
  let sharedWord = false;
  for (let i = 0, j = 0; i < a.length && j < b.length; ) {
    if (a[i] === b[j]) {
      keptA[i] = keptB[j] = true;
      if (a[i].trim() !== "") sharedWord = true;
      i++;
      j++;
    } else if (common[i + 1][j] >= common[i][j + 1]) i++;
    else j++;
  }
  if (!sharedWord) return none;
  return { removed: rangesOf(a, keptA), added: rangesOf(b, keptB) };
}

/**
 * The runs of words not kept, as ranges of the line they were cut from; two runs only spaces apart are one, so a space
 * both lines happen to share does not split a changed phrase.
 */
function rangesOf(words: string[], kept: boolean[]): Mark[] {
  const ranges: Mark[] = [];
  let at = 0;
  let spacesSince = true;
  words.forEach((word, index) => {
    const end = at + word.length;
    if (!kept[index]) {
      const last = ranges[ranges.length - 1];
      if (last !== undefined && spacesSince) last.end = end;
      else ranges.push({ start: at, end });
      spacesSince = true;
    } else if (word.trim() !== "") spacesSince = false;
    at = end;
  });
  return ranges;
}

/**
 * The rows of the blocks with their numbers, and the text before and after as far as the blocks show it, for the
 * highlighter: a row's `at` is its line in the one it is drawn from, the text after for an unchanged line. A run of
 * removed lines followed by as many added ones is compared line by line, word by word.
 */
function rowsOf(blocks: DiffBlock[]): { groups: { block: DiffBlock; rows: Row[] }[]; before: string[]; after: string[] } {
  const before: string[] = [];
  const after: string[] = [];
  const groups = blocks.map((block) => ({
    block,
    rows: block.lines.map((text, index): Row => {
      const old = block.kind === "added" ? null : block.old_start + index;
      const now = block.kind === "removed" ? null : block.new_start + index;
      if (block.kind !== "added") before.push(text);
      if (block.kind !== "removed") after.push(text);
      const at = block.kind === "removed" ? before.length - 1 : after.length - 1;
      return { kind: block.kind, old, new: now, text, at, words: [] };
    }),
  }));
  groups.forEach((group, index) => {
    const next = groups[index + 1];
    if (group.block.kind !== "removed" || next?.block.kind !== "added" || next.rows.length !== group.rows.length) return;
    group.rows.forEach((row, line) => {
      const words = changedWords(row.text, next.rows[line].text);
      row.words = words.removed;
      next.rows[line].words = words.added;
    });
  });
  return { groups, before, after };
}

/** Where each line of `lines` starts in their text joined by line breaks. */
function lineStarts(lines: string[]): number[] {
  const starts: number[] = [];
  let at = 0;
  for (const line of lines) {
    starts.push(at);
    at += line.length + 1;
  }
  return starts;
}

/**
 * The lines of a draft or an edit compared in one column, as an editor shows a diff: each line with its number in the
 * file before and after (`numbered`, when the numbers count in the file), its sign and its text, highlighted by the
 * file's extension; the words a changed line changes are lit, what stays is folded, unless it is `unfolded`.
 */
export function DiffView({
  blocks,
  path,
  numbered = true,
  unfolded = false,
}: {
  blocks: DiffBlock[];
  path: string;
  numbered?: boolean;
  unfolded?: boolean;
}) {
  const { groups, before, after } = rowsOf(blocks);
  const language = languageOf(path);
  const oldTokens = useTokens(before.join("\n"), language);
  const newTokens = useTokens(after.join("\n"), language);
  const oldStarts = lineStarts(before);
  const newStarts = lineStarts(after);

  const line = (row: Row, key: number): ReactNode => {
    const fromOld = row.kind === "removed";
    const tokens = fromOld ? oldTokens : newTokens;
    const lines = fromOld ? before : after;
    const start = (fromOld ? oldStarts : newStarts)[row.at];
    const coloured = tokens !== null && tokens.length === lines.length ? tokens[row.at] : null;
    const pieces: Piece[] = coloured ? piecesOf(coloured, start) : [{ text: row.text, offset: 0 }];
    const Tag = fromOld ? "del" : "ins";
    return (
      <div key={key} className={`diff-row diff-row--${row.kind}`}>
        {numbered && (
          <>
            <span className="diff-num" aria-hidden="true">
              {row.old ?? ""}
            </span>
            <span className="diff-num" aria-hidden="true">
              {row.new ?? ""}
            </span>
          </>
        )}
        <span className="diff-sign" aria-hidden="true">
          {SIGNS[row.kind]}
        </span>
        <span className="diff-code">
          {withMarks(pieces, row.words, (run, at) => (
            <Tag key={`w${at}`}>{run}</Tag>
          ))}
        </span>
      </div>
    );
  };

  return (
    <div className={numbered ? "diff" : "diff diff--plain"}>
      {groups.map(({ block, rows }, index) =>
        block.kind === "unchanged" ? (
          <details key={index} className="diff-fold" open={unfolded}>
            <summary>без изменений · {lineCount(rows.length)}</summary>
            {rows.map(line)}
          </details>
        ) : (
          <section key={index} aria-label={REGION_LABELS[block.kind]} className={`diff-block diff-block--${block.kind}`}>
            {rows.map(line)}
          </section>
        ),
      )}
    </div>
  );
}
