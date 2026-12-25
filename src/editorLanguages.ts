import { HighlightStyle, StreamLanguage, syntaxHighlighting } from "@codemirror/language";
import type { Extension } from "@codemirror/state";
import { tags } from "@lezer/highlight";

const javascript = (jsx: boolean, typescript: boolean) => async () =>
  (await import("@codemirror/lang-javascript")).javascript({ jsx, typescript });
const markdown = async () => (await import("@codemirror/lang-markdown")).markdown();

/** The languages the editor colours, by file extension, each loaded when a file of it is opened. */
const LANGUAGES: Record<string, (() => Promise<Extension>) | undefined> = {
  ts: javascript(false, true),
  tsx: javascript(true, true),
  js: javascript(true, false),
  jsx: javascript(true, false),
  json: async () => (await import("@codemirror/lang-json")).json(),
  css: async () => (await import("@codemirror/lang-css")).css(),
  md: markdown,
  markdown,
  rs: async () => (await import("@codemirror/lang-rust")).rust(),
  py: async () => (await import("@codemirror/lang-python")).python(),
  java: async () => (await import("@codemirror/lang-java")).java(),
  go: async () => (await import("@codemirror/lang-go")).go(),
  vue: async () => (await import("@codemirror/lang-vue")).vue(),
  /* Its tags, scripts and styles are those of HTML; its blocks stay plain. */
  svelte: async () => (await import("@codemirror/lang-html")).html(),
  cs: async () => StreamLanguage.define((await import("@codemirror/legacy-modes/mode/clike")).csharp),
  kt: async () => StreamLanguage.define((await import("@codemirror/legacy-modes/mode/clike")).kotlin),
  toml: async () => StreamLanguage.define((await import("@codemirror/legacy-modes/mode/toml")).toml),
};

/** What colours the file at `path`; null when the editor knows no such language, so the file is edited plain. */
export async function languageFor(path: string): Promise<Extension | null> {
  const extension = /\.([a-z0-9]+)$/i.exec(path)?.[1]?.toLowerCase() ?? "";
  return LANGUAGES[extension]?.() ?? null;
}

/** The colours of the text, from the window's own palette, so they follow its theme. */
export const COLOURS = syntaxHighlighting(
  HighlightStyle.define([
    { tag: tags.comment, color: "var(--fg3)" },
    { tag: [tags.keyword, tags.modifier, tags.operatorKeyword, tags.self], color: "var(--docs)" },
    { tag: [tags.string, tags.special(tags.string), tags.regexp, tags.character], color: "var(--hue-info)" },
    { tag: [tags.number, tags.bool, tags.null, tags.atom, tags.escape], color: "var(--code)" },
    { tag: [tags.typeName, tags.className, tags.namespace, tags.tagName], color: "var(--report)" },
    { tag: [tags.function(tags.variableName), tags.function(tags.propertyName), tags.attributeName, tags.macroName], color: "var(--client)" },
    { tag: [tags.propertyName, tags.definition(tags.propertyName)], color: "var(--hue-sum)" },
    { tag: [tags.link, tags.url], color: "var(--client)" },
    { tag: tags.heading, color: "var(--fg)", fontWeight: "600" },
    { tag: tags.strong, fontWeight: "600" },
    { tag: tags.emphasis, fontStyle: "italic" },
    { tag: tags.strikethrough, textDecoration: "line-through" },
    { tag: [tags.processingInstruction, tags.contentSeparator, tags.meta], color: "var(--fg3)" },
    { tag: tags.monospace, color: "var(--hue-info)" },
  ]),
);
