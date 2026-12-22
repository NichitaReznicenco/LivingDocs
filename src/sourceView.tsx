import { CSSProperties, Fragment, ReactNode } from "react";
import type { ThemedToken } from "shiki/core";

import { languageOf, useTokens } from "./highlight";
import { Lit, litAt, litRun, Mark, sameLit } from "./marks";

/** A run of a line's text at `offset` of the file, coloured when the highlighter gave it a style. */
export type Piece = { text: string; offset: number; style?: CSSProperties };

/** A line's tokens as pieces, their offsets counted from `from` (a line's own start, for offsets within the line). */
export function piecesOf(tokens: ThemedToken[], from = 0): Piece[] {
  return tokens.map((token) => ({
    text: token.content,
    offset: token.offset - from,
    style: (token.htmlStyle ?? (token.color ? { color: token.color } : undefined)) as CSSProperties | undefined,
  }));
}

/** Offsets of `text` once its CRLF line breaks are LF, as the lines and the highlighter count them. */
function withoutCarriageReturns(text: string, marks: Mark[]): { text: string; marks: Mark[] } {
  if (!text.includes("\r")) return { text, marks };
  const shift = (offset: number) => offset - (text.slice(0, offset).match(/\r(?=\n)/g)?.length ?? 0);
  return {
    text: text.replace(/\r\n/g, "\n"),
    marks: marks.map((mark) => ({ ...mark, start: shift(mark.start), end: shift(mark.end) })),
  };
}

/**
 * The pieces cut at the marks' edges, those under the same marks wrapped together: by `wrap`, if given, or as a quote
 * and a problem's place are shown in a file; `seen` tells the problems whose place has begun before these pieces.
 */
export function withMarks(
  pieces: Piece[],
  marks: Mark[],
  wrap?: (run: ReactNode[], first: number) => ReactNode,
  seen: Set<number> = new Set(),
): ReactNode[] {
  const cut: (Piece & { lit: Lit })[] = [];
  for (const piece of pieces) {
    const end = piece.offset + piece.text.length;
    const edges = new Set([piece.offset, end]);
    for (const mark of marks) {
      if (mark.start > piece.offset && mark.start < end) edges.add(mark.start);
      if (mark.end > piece.offset && mark.end < end) edges.add(mark.end);
    }
    const sorted = [...edges].sort((a, b) => a - b);
    for (let index = 0; index + 1 < sorted.length; index++) {
      const from = sorted[index];
      const text = piece.text.slice(from - piece.offset, sorted[index + 1] - piece.offset);
      cut.push({ text, offset: from, style: piece.style, lit: litAt(marks, from) });
    }
  }
  const shown = (piece: Piece, key: number) =>
    piece.style ? (
      <span key={key} style={piece.style}>
        {piece.text}
      </span>
    ) : (
      piece.text
    );
  const nodes: ReactNode[] = [];
  for (let index = 0; index < cut.length; ) {
    const { lit } = cut[index];
    if (!lit.quoted && lit.problems.length === 0) {
      nodes.push(shown(cut[index], index));
      index++;
      continue;
    }
    const run: ReactNode[] = [];
    let text = "";
    const first = index;
    while (index < cut.length && sameLit(cut[index].lit, lit)) {
      run.push(shown(cut[index], index));
      text += cut[index].text;
      index++;
    }
    nodes.push(wrap ? wrap(run, first) : litRun(run, text, lit, -1 - first, seen));
  }
  return nodes;
}

/** The numbers of the problems whose place begins at `from`–`to`. */
const beginning = (marks: Mark[], from: number, to: number) =>
  marks.flatMap(({ problem, start }) => (problem !== undefined && start >= from && start < to ? [problem] : []));

type Cards = (ids: number[]) => ReactNode;

/**
 * A file's text line by line, each line numbered (the number is drawn by CSS from `data-line`, so it is never part of
 * the text) and highlighted by the file's extension once the highlighter is ready; until then, and for a file with no
 * grammar, it is plain. `marks` are ranges of `text` lit line by line; `cards` gives the open cards of the problems so
 * numbered, put under the line each one begins on.
 */
export function SourceView({ text, path, marks = [], cards }: { text: string; path: string; marks?: Mark[]; cards?: Cards }) {
  const plain = withoutCarriageReturns(text, marks);
  const tokens = useTokens(plain.text, languageOf(path));
  const lines = plain.text.split("\n");
  const seen = new Set<number>();
  let offset = 0;
  return (
    <div className="src">
      {lines.map((line, index) => {
        const start = offset;
        offset += line.length + 1;
        const coloured = tokens !== null && tokens.length === lines.length ? tokens[index] : null;
        const pieces: Piece[] = coloured ? piecesOf(coloured) : [{ text: line, offset: start }];
        return (
          <Fragment key={index}>
            <div className="src-line" data-line={index + 1}>
              {withMarks(pieces, plain.marks, undefined, seen)}
            </div>
            {cards?.(beginning(plain.marks, start, offset))}
          </Fragment>
        );
      })}
    </div>
  );
}

/** The text of a PDF as it was read, its marks lit; a problem's cards stand under the line it begins on. */
export function PlainView({ text, marks, cards }: { text: string; marks: Mark[]; cards: Cards }) {
  const ends = marks.flatMap(({ problem, start }) => {
    const end = text.indexOf("\n", start);
    return problem === undefined || end < 0 ? [] : [end + 1];
  });
  const edges = [...new Set([0, ...ends, text.length])].sort((a, b) => a - b);
  const seen = new Set<number>();
  return edges.slice(0, -1).map((from, index) => (
    <Fragment key={from}>
      {withMarks([{ text: text.slice(from, edges[index + 1]), offset: from }], marks, undefined, seen)}
      {cards(beginning(marks, from, edges[index + 1]))}
    </Fragment>
  ));
}
