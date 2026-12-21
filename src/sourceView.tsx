import { CSSProperties, ReactNode } from "react";

import { languageOf, useTokens } from "./highlight";
import { Mark } from "./markdown";

/** A run of a line's text at `offset` of the file, coloured when the highlighter gave it a style. */
type Piece = { text: string; offset: number; style?: CSSProperties };

/** Offsets of `text` once its CRLF line breaks are LF, as the lines and the highlighter count them. */
function withoutCarriageReturns(text: string, marks: Mark[]): { text: string; marks: Mark[] } {
  if (!text.includes("\r")) return { text, marks };
  const shift = (offset: number) => offset - (text.slice(0, offset).match(/\r(?=\n)/g)?.length ?? 0);
  return {
    text: text.replace(/\r\n/g, "\n"),
    marks: marks.map((mark) => ({ start: shift(mark.start), end: shift(mark.end) })),
  };
}

/** The pieces cut at the marks' edges, each run of marked ones wrapped in one `<mark>`. */
function withMarks(pieces: Piece[], marks: Mark[]): ReactNode[] {
  const cut: (Piece & { marked: boolean })[] = [];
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
      const marked = marks.some((mark) => mark.start <= from && mark.end > from);
      cut.push({ text, offset: from, style: piece.style, marked });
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
    if (!cut[index].marked) {
      nodes.push(shown(cut[index], index));
      index++;
      continue;
    }
    const run: ReactNode[] = [];
    const first = index;
    while (index < cut.length && cut[index].marked) {
      run.push(shown(cut[index], index));
      index++;
    }
    nodes.push(<mark key={`m${first}`}>{run}</mark>);
  }
  return nodes;
}

/**
 * A file's text line by line, each line numbered (the number is drawn by CSS from `data-line`, so it is never part of
 * the text) and highlighted by the file's extension once the highlighter is ready; until then, and for a file with no
 * grammar, it is plain. `marks` are ranges of `text` lit as `<mark>`, one per line they cover.
 */
export function SourceView({ text, path, marks = [] }: { text: string; path: string; marks?: Mark[] }) {
  const plain = withoutCarriageReturns(text, marks);
  const tokens = useTokens(plain.text, languageOf(path));
  const lines = plain.text.split("\n");
  let offset = 0;
  return (
    <div className="src">
      {lines.map((line, index) => {
        const start = offset;
        offset += line.length + 1;
        const coloured = tokens !== null && tokens.length === lines.length ? tokens[index] : null;
        const pieces: Piece[] = coloured
          ? coloured.map((token) => ({
              text: token.content,
              offset: token.offset,
              style: (token.htmlStyle ?? (token.color ? { color: token.color } : undefined)) as CSSProperties | undefined,
            }))
          : [{ text: line, offset: start }];
        return (
          <div key={index} className="src-line" data-line={index + 1}>
            {withMarks(pieces, plain.marks)}
          </div>
        );
      })}
    </div>
  );
}
