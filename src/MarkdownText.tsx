import { ReactNode } from "react";

type Block =
  | { kind: "heading"; level: number; text: string; line: number }
  | { kind: "list"; ordered: boolean; items: string[] }
  | { kind: "paragraph"; text: string }
  | { kind: "code"; text: string }
  | { kind: "table"; header: string[]; rows: string[][] }
  | { kind: "quote"; text: string };

const HEADING = /^(#{1,6})\s+(.*)$/;
const BULLET = /^\s*[-*+]\s+(.*)$/;
const NUMBERED = /^\s*\d+[.)]\s+(.*)$/;
const FENCE = /^\s*(`{3,}|~{3,})/;
const TABLE_ROW = /^\s*\|.*\|\s*$/;
const TABLE_RULE = /^\s*\|?(\s*:?-{3,}:?\s*\|)+\s*(:?-{3,}:?\s*)?\|?\s*$/;
const QUOTE = /^\s*>\s?(.*)$/;
const INLINE = /(\*\*[^*\n]+\*\*|`[^`\n]+`)/;
/** The file's top heading sits under the panel's own title. */
const HEADING_SHIFT = 2;
const DEEPEST_HEADING = 6;

/** A table row's cells, the outer pipes dropped. */
function cellsOf(row: string): string[] {
  return row
    .trim()
    .replace(/^\||\|$/g, "")
    .split("|")
    .map((cell) => cell.trim());
}

/**
 * Headings, bullet and numbered lists, fenced code kept line by line (its `#` lines are no headings), pipe tables,
 * quotes, and paragraphs split by blank lines; the rest of Markdown stays as text.
 */
function blocksOf(text: string): Block[] {
  const blocks: Block[] = [];
  let paragraph: string[] = [];
  const endParagraph = () => {
    if (paragraph.length > 0) blocks.push({ kind: "paragraph", text: paragraph.join(" ") });
    paragraph = [];
  };
  const addItem = (ordered: boolean, item: string) => {
    endParagraph();
    const last = blocks[blocks.length - 1];
    if (last?.kind === "list" && last.ordered === ordered) last.items.push(item);
    else blocks.push({ kind: "list", ordered, items: [item] });
  };

  const lines = text.split(/\r?\n/);
  for (let at = 0; at < lines.length; at++) {
    const line = lines[at];
    const fence = FENCE.exec(line);
    if (fence) {
      endParagraph();
      const marker = fence[1];
      const code: string[] = [];
      for (at++; at < lines.length && !lines[at].trim().startsWith(marker); at++) code.push(lines[at]);
      blocks.push({ kind: "code", text: code.join("\n") });
      continue;
    }
    if (TABLE_ROW.test(line) && at + 1 < lines.length && TABLE_RULE.test(lines[at + 1])) {
      endParagraph();
      const rows: string[][] = [];
      for (at += 2; at < lines.length && TABLE_ROW.test(lines[at]); at++) rows.push(cellsOf(lines[at]));
      at--;
      blocks.push({ kind: "table", header: cellsOf(line), rows });
      continue;
    }
    const quote = QUOTE.exec(line);
    if (quote) {
      endParagraph();
      const last = blocks[blocks.length - 1];
      if (last?.kind === "quote" && QUOTE.test(lines[at - 1] ?? "")) last.text += ` ${quote[1].trim()}`;
      else blocks.push({ kind: "quote", text: quote[1].trim() });
      continue;
    }
    const heading = HEADING.exec(line);
    const bullet = BULLET.exec(line);
    const numbered = NUMBERED.exec(line);
    if (heading) {
      endParagraph();
      blocks.push({ kind: "heading", level: heading[1].length, text: heading[2], line: at });
    } else if (bullet) addItem(false, bullet[1]);
    else if (numbered) addItem(true, numbered[1]);
    else if (line.trim() === "") endParagraph();
    else paragraph.push(line.trim());
  }
  endParagraph();
  return blocks;
}

/** The file's headings in order, with their Markdown level and 0-based line: what an outline lists. */
export function headingsOf(text: string): { level: number; text: string; line: number }[] {
  return blocksOf(text).flatMap((block) =>
    block.kind === "heading" ? [{ level: block.level, text: block.text, line: block.line }] : [],
  );
}

function Inline({ text }: { text: string }) {
  return (
    <>
      {text.split(INLINE).map((part, index): ReactNode => {
        if (index % 2 === 0) return part;
        if (part.startsWith("**")) return <strong key={index}>{part.slice(2, -2)}</strong>;
        return <code key={index}>{part.slice(1, -1)}</code>;
      })}
    </>
  );
}

/**
 * A Markdown file laid out from React elements only, so the file's text can never inject markup. `headingId` names the
 * n-th heading (in the order of `headingsOf`), so an outline can lead to it.
 */
export function MarkdownText({ text, headingId }: { text: string; headingId?: (index: number) => string }) {
  let headings = 0;
  return (
    <div className="markdown">
      {blocksOf(text).map((block, index) => {
        if (block.kind === "heading") {
          const Tag = `h${Math.min(block.level + HEADING_SHIFT, DEEPEST_HEADING)}` as "h3";
          return (
            <Tag key={index} id={headingId?.(headings++)}>
              <Inline text={block.text} />
            </Tag>
          );
        }
        if (block.kind === "code") {
          return (
            <pre key={index}>
              <code>{block.text}</code>
            </pre>
          );
        }
        if (block.kind === "table") {
          return (
            <div key={index} className="markdown-table">
              <table>
                <thead>
                  <tr>
                    {block.header.map((cell, cellIndex) => (
                      <th key={cellIndex}>
                        <Inline text={cell} />
                      </th>
                    ))}
                  </tr>
                </thead>
                <tbody>
                  {block.rows.map((row, rowIndex) => (
                    <tr key={rowIndex}>
                      {row.map((cell, cellIndex) => (
                        <td key={cellIndex}>
                          <Inline text={cell} />
                        </td>
                      ))}
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          );
        }
        if (block.kind === "quote") {
          return (
            <blockquote key={index}>
              <Inline text={block.text} />
            </blockquote>
          );
        }
        if (block.kind === "list") {
          const Tag = block.ordered ? "ol" : "ul";
          return (
            <Tag key={index}>
              {block.items.map((item, itemIndex) => (
                <li key={itemIndex}>
                  <Inline text={item} />
                </li>
              ))}
            </Tag>
          );
        }
        return (
          <p key={index}>
            <Inline text={block.text} />
          </p>
        );
      })}
    </div>
  );
}
