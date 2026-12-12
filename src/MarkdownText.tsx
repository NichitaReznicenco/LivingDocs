import { ReactNode } from "react";

type Block =
  | { kind: "heading"; level: number; text: string }
  | { kind: "list"; ordered: boolean; items: string[] }
  | { kind: "paragraph"; text: string };

const HEADING = /^(#{1,6})\s+(.*)$/;
const BULLET = /^\s*[-*+]\s+(.*)$/;
const NUMBERED = /^\s*\d+[.)]\s+(.*)$/;
const INLINE = /(\*\*[^*\n]+\*\*|`[^`\n]+`)/;
/** The file's top heading sits under the panel's own title. */
const HEADING_SHIFT = 2;
const DEEPEST_HEADING = 6;

/** Headings, bullet and numbered lists, and paragraphs split by blank lines; the rest of Markdown stays as text. */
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

  for (const line of text.split(/\r?\n/)) {
    const heading = HEADING.exec(line);
    const bullet = BULLET.exec(line);
    const numbered = NUMBERED.exec(line);
    if (heading) {
      endParagraph();
      blocks.push({ kind: "heading", level: heading[1].length, text: heading[2] });
    } else if (bullet) addItem(false, bullet[1]);
    else if (numbered) addItem(true, numbered[1]);
    else if (line.trim() === "") endParagraph();
    else paragraph.push(line.trim());
  }
  endParagraph();
  return blocks;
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

/** A Markdown file laid out from React elements only, so the file's text can never inject markup. */
export function MarkdownText({ text }: { text: string }) {
  return (
    <div className="markdown">
      {blocksOf(text).map((block, index) => {
        if (block.kind === "heading") {
          const Tag = `h${Math.min(block.level + HEADING_SHIFT, DEEPEST_HEADING)}` as "h3";
          return (
            <Tag key={index}>
              <Inline text={block.text} />
            </Tag>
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
