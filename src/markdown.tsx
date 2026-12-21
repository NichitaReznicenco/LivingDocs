import { Fragment, MouseEvent, ReactNode } from "react";
import type { Nodes, Paragraph, Parents, Root, TableCell } from "mdast";
import remarkGfm from "remark-gfm";
import remarkParse from "remark-parse";
import { unified } from "unified";

/** A range of the file's text to mark, in string offsets: a quote of a footnote. */
export type Mark = { start: number; end: number };

const parser = unified().use(remarkParse).use(remarkGfm);
/** Trees of the texts parsed last: a document tab lays out, outlines and cuts the same text many times a keystroke. */
const parsed = new Map<string, Root>();
const KEPT_TREES = 64;

/** The file's Markdown (CommonMark and GFM) as a tree whose nodes know where they stand in `text`. */
export function parseMarkdown(text: string): Root {
  const kept = parsed.get(text);
  if (kept !== undefined) return kept;
  const tree = parser.parse(text);
  if (parsed.size >= KEPT_TREES) parsed.delete(parsed.keys().next().value as string);
  parsed.set(text, tree);
  return tree;
}

/** A heading of the file as an outline lists it: its Markdown level, its visible text, its 0-based line. */
export type Heading = { level: number; text: string; line: number };

/** The visible text of a node, its markup dropped. */
function plainText(node: Nodes): string {
  if ("value" in node && typeof node.value === "string" && node.type !== "html") return node.value;
  return "children" in node ? (node.children as Nodes[]).map(plainText).join("") : "";
}

/**
 * Whether `node` heads a part of the file in its outline: a `#` heading standing at the top of the file, not in a quote,
 * a list or a code block, so it starts a line where a section can be cut. An underlined line is none: YAML front matter
 * between `---` reads as one.
 */
function outlined(node: Nodes, text: string): node is HeadingNode {
  const start = startOf(node);
  return node.type === "heading" && start !== undefined && text[start] === "#";
}

type HeadingNode = Extract<Nodes, { type: "heading" }>;

/** The file's headings in order, those `outlined`. */
export function headingsOf(text: string): Heading[] {
  return parseMarkdown(text).children.flatMap((node) =>
    outlined(node, text)
      ? [{ level: node.depth, text: plainText(node), line: (node.position?.start.line ?? 1) - 1 }]
      : [],
  );
}

/** The file's top heading sits under the window's own title. */
const HEADING_SHIFT = 2;
const DEEPEST_HEADING = 6;
const ALERT = /^\[!(NOTE|TIP|IMPORTANT|WARNING|CAUTION)\][ \t]*\r?\n?/i;
const ALERT_TITLES: Record<string, string> = {
  note: "Заметка",
  tip: "Совет",
  important: "Важно",
  warning: "Внимание",
  caution: "Осторожно",
};

type Context = { text: string; marks: Mark[]; hideBefore: number; tight?: boolean; ids?: Map<Nodes, string> };

const startOf = (node: Nodes) => node.position?.start.offset;
const endOf = (node: Nodes) => node.position?.end.offset;

/**
 * Where each letter of `value` stands in `text`, the value lying at `from`–`to` of it. The parser drops some of the
 * file's characters from a value (the `> ` of a quote's next lines, a list item's indent, an escape's backslash), so
 * the letters are matched in order, skipping what was dropped; null when they cannot be matched.
 */
function positionsOf(value: string, from: number, to: number, text: string): number[] | null {
  if (to - from === value.length) return Array.from(value, (_, index) => from + index);
  const positions: number[] = [];
  let at = from;
  for (const letter of value) {
    while (at < to && text[at] !== letter) at++;
    if (at >= to) return null;
    positions.push(at);
    at++;
  }
  return positions;
}

/**
 * `value`, which stands at `from`–`to` of the file, with the letters under a mark wrapped in `<mark>`, one per run, and
 * the letters before `hideBefore` (a note's `[!IMPORTANT]` marker) left out. A value whose letters cannot be found in
 * the file is marked whole when a mark touches it.
 */
function withMarks(
  value: string,
  from: number | undefined,
  to: number | undefined,
  context: Context,
): ReactNode {
  const { marks, hideBefore, text } = context;
  if (from === undefined || to === undefined) return value;
  const positions = positionsOf(value, from, to, text);
  if (positions === null) {
    const shown = from < hideBefore ? value.replace(ALERT, "") : value;
    return marks.some((mark) => mark.start < to && mark.end > from) ? <mark>{shown}</mark> : shown;
  }
  const pieces: ReactNode[] = [];
  let run = "";
  let runMarked = false;
  const flush = () => {
    if (run !== "") pieces.push(runMarked ? <mark key={pieces.length}>{run}</mark> : run);
    run = "";
  };
  for (let index = 0; index < value.length; index++) {
    const at = positions[index];
    if (at < hideBefore) continue;
    const marked = marks.some((mark) => mark.start <= at && mark.end > at);
    if (marked !== runMarked) {
      flush();
      runMarked = marked;
    }
    run += value[index];
  }
  flush();
  return pieces.length === 1 && typeof pieces[0] === "string" ? pieces[0] : <>{pieces}</>;
}

/** Where a node's literal value (inline code, a code block) starts in the file: after its fence or backticks. */
function valueStart(node: Nodes & { value: string }, text: string): number | undefined {
  const start = startOf(node);
  const end = endOf(node);
  if (start === undefined || end === undefined) return undefined;
  const at = text.slice(start, end).indexOf(node.value);
  return at < 0 ? undefined : start + at;
}

function children(node: Parents, context: Context): ReactNode {
  return node.children.map((child, index) => <Fragment key={index}>{render(child as Nodes, context)}</Fragment>);
}

/** A paragraph's inline content, for places that hold it without a `<p>`: a task item, a table cell. */
function inline(node: Paragraph | TableCell, context: Context): ReactNode {
  return children(node, context);
}

/** The note kind of a `> [!IMPORTANT]` quote and where its marker ends, or null for an ordinary quote. */
function alertOf(node: Nodes, text: string): { kind: string; after: number } | null {
  if (node.type !== "blockquote") return null;
  const first = node.children[0];
  const start = first?.type === "paragraph" ? startOf(first) : undefined;
  if (start === undefined) return null;
  const found = ALERT.exec(text.slice(start));
  return found ? { kind: found[1].toLowerCase(), after: start + found[0].length } : null;
}

function render(node: Nodes, context: Context): ReactNode {
  const { text } = context;
  switch (node.type) {
    case "root":
      return children(node, context);
    case "paragraph": {
      const end = endOf(node);
      if (end !== undefined && end <= context.hideBefore) return null;
      return <p>{children(node, context)}</p>;
    }
    case "heading": {
      const Tag = `h${Math.min(node.depth + HEADING_SHIFT, DEEPEST_HEADING)}` as "h3";
      return <Tag id={context.ids?.get(node)}>{children(node, context)}</Tag>;
    }
    case "text": {
      const to = endOf(node);
      if (to !== undefined && to <= context.hideBefore) return null;
      return withMarks(node.value, startOf(node), to, context);
    }
    case "strong":
      return <strong>{children(node, context)}</strong>;
    case "emphasis":
      return <em>{children(node, context)}</em>;
    case "delete":
      return <del>{children(node, context)}</del>;
    case "inlineCode": {
      const from = valueStart(node, text);
      return <code>{withMarks(node.value, from, from === undefined ? undefined : from + node.value.length, context)}</code>;
    }
    case "code": {
      const from = valueStart(node, text);
      return (
        <pre>
          <code>{withMarks(node.value, from, from === undefined ? undefined : from + node.value.length, context)}</code>
        </pre>
      );
    }
    case "html":
      return withMarks(node.value, startOf(node), endOf(node), context);
    case "break":
      return <br />;
    case "thematicBreak":
      return <hr />;
    case "link":
      return (
        <a href={node.url} title={node.url} onClick={keepWindow} onAuxClick={keepWindow}>
          {children(node, context)}
        </a>
      );
    case "linkReference":
      return children(node, context);
    case "image":
    case "imageReference":
      return node.alt ? <span className="md-image">[{node.alt}]</span> : null;
    case "footnoteReference":
      return <sup>[{node.label ?? node.identifier}]</sup>;
    case "footnoteDefinition":
      return (
        <div className="md-footnote">
          <sup>[{node.label ?? node.identifier}]</sup> {children(node, context)}
        </div>
      );
    case "definition":
      return null;
    case "blockquote": {
      const alert = alertOf(node, text);
      if (alert === null) return <blockquote>{children(node, context)}</blockquote>;
      return (
        <div role="note" className={`md-alert md-alert--${alert.kind}`}>
          <p className="md-alert-title">{ALERT_TITLES[alert.kind]}</p>
          {children(node, { ...context, hideBefore: alert.after })}
        </div>
      );
    }
    case "list": {
      const Tag = node.ordered ? "ol" : "ul";
      return (
        <Tag start={node.ordered && node.start !== null && node.start !== 1 ? node.start : undefined}>
          {children(node, { ...context, tight: !node.spread })}
        </Tag>
      );
    }
    case "listItem": {
      if (node.checked === null || node.checked === undefined) {
        if (!context.tight) return <li>{children(node, context)}</li>;
        return (
          <li>
            {node.children.map((child, index) => (
              <Fragment key={index}>
                {child.type === "paragraph" ? inline(child, context) : render(child as Nodes, context)}
              </Fragment>
            ))}
          </li>
        );
      }
      const [first, ...rest] = node.children;
      return (
        <li className="md-task">
          <label>
            <input type="checkbox" checked={node.checked} disabled readOnly />{" "}
            {first?.type === "paragraph" ? inline(first, context) : render(first as Nodes, context)}
          </label>
          {rest.map((child, index) => (
            <Fragment key={index}>{render(child as Nodes, context)}</Fragment>
          ))}
        </li>
      );
    }
    case "table": {
      const [head, ...body] = node.children;
      const align = (index: number) => node.align?.[index] ?? undefined;
      return (
        <div className="markdown-table">
          <table>
            {head && (
              <thead>
                <tr>
                  {head.children.map((cell, index) => (
                    <th key={index} style={{ textAlign: align(index) }}>
                      {inline(cell, context)}
                    </th>
                  ))}
                </tr>
              </thead>
            )}
            <tbody>
              {body.map((row, rowIndex) => (
                <tr key={rowIndex}>
                  {row.children.map((cell, index) => (
                    <td key={index} style={{ textAlign: align(index) }}>
                      {inline(cell, context)}
                    </td>
                  ))}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      );
    }
    default:
      return "children" in node ? children(node as Parents, context) : null;
  }
}

/** A link of a file never leads the window away from the app. */
function keepWindow(event: MouseEvent) {
  event.preventDefault();
}

/**
 * A Markdown file laid out from React elements only, so the file's text can never inject markup: its raw HTML is shown
 * as text. `marks` are ranges of `text` lit as `<mark>`, piece by piece across inline markup, so only visible text is lit.
 * `headingId` names the n-th heading, in the order of `headingsOf`, so an outline can lead to it.
 */
export function MarkdownView({
  text,
  marks = [],
  headingId,
}: {
  text: string;
  marks?: Mark[];
  headingId?: (index: number) => string;
}) {
  const sorted = [...marks].sort((a, b) => a.start - b.start);
  const tree = parseMarkdown(text);
  const ids =
    headingId === undefined
      ? undefined
      : new Map(
          tree.children.filter((node) => outlined(node, text)).map((node, index) => [node as Nodes, headingId(index)]),
        );
  return <div className="markdown md-view">{render(tree, { text, marks: sorted, hideBefore: -1, ids })}</div>;
}
