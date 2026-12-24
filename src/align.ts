import type { Options, Plugin } from "prettier";

type Language = { parser: string; plugins: () => Promise<Plugin[]> };

const estree = () => import("prettier/plugins/estree");
const babel = () => import("prettier/plugins/babel");
const typescript = () => import("prettier/plugins/typescript");
const postcss = () => import("prettier/plugins/postcss");
const html = () => import("prettier/plugins/html");
const markdown = () => import("prettier/plugins/markdown");

/** The plugins of one language, loaded when a file of it is first aligned. */
const plugins =
  (...load: (() => Promise<{ default: Plugin }>)[]) =>
  () =>
    Promise.all(load.map(async (one) => (await one()).default));

const TYPESCRIPT: Language = { parser: "typescript", plugins: plugins(typescript, estree) };
const JAVASCRIPT: Language = { parser: "babel", plugins: plugins(babel, estree) };
const MARKDOWN: Language = { parser: "markdown", plugins: plugins(markdown) };
const css = (parser: string): Language => ({ parser, plugins: plugins(postcss) });

const LANGUAGES: Record<string, Language | undefined> = {
  ts: TYPESCRIPT,
  tsx: TYPESCRIPT,
  js: JAVASCRIPT,
  jsx: JAVASCRIPT,
  json: { parser: "json", plugins: plugins(babel, estree) },
  css: css("css"),
  md: MARKDOWN,
  markdown: MARKDOWN,
  vue: { parser: "vue", plugins: plugins(html, typescript, babel, postcss, estree) },
};
/** The languages of a Vue file's blocks, by their `lang`; a block of any other stays as it is. */
const BLOCKS: Record<string, Language | undefined> = { ts: TYPESCRIPT, tsx: TYPESCRIPT, js: JAVASCRIPT, jsx: JAVASCRIPT, css: css("css"), scss: css("scss"), less: css("less") };

/** The settings of a project that tell how its text looks. The rest would change what is parsed or run its programs. */
const LOOKS = [
  "printWidth",
  "tabWidth",
  "useTabs",
  "semi",
  "singleQuote",
  "jsxSingleQuote",
  "quoteProps",
  "trailingComma",
  "bracketSpacing",
  "objectWrap",
  "bracketSameLine",
  "arrowParens",
  "proseWrap",
  "htmlWhitespaceSensitivity",
  "vueIndentScriptAndStyle",
  "singleAttributePerLine",
  "embeddedLanguageFormatting",
  "experimentalTernaries",
  "experimentalOperatorPosition",
] as const;

/** Why a text was not aligned: a mistake at `offset` of it, or, with none, something else, which `message` tells. */
export class NotAligned extends Error {
  constructor(
    readonly offset: number | null,
    message: string,
  ) {
    super(message);
  }
}

function languageOf(path: string): Language | undefined {
  /* npm writes these two itself, and in this very form. */
  if (/(^|\/)package(-lock)?\.json$/.test(path)) return { parser: "json-stringify", plugins: plugins(babel, estree) };
  return LANGUAGES[/\.([a-z]+)$/i.exec(path)?.[1].toLowerCase() ?? ""];
}

/** Whether files like the one at `path` can be aligned. */
export const aligns = (path: string) => languageOf(path) !== undefined;

/**
 * The text of the file at `path` with its indents, line breaks and tables aligned as `settings` say; the lines end in LF.
 * Rejects with `NotAligned` when the text has a mistake: nothing of it is aligned then.
 */
export async function align(path: string, text: string, settings: Record<string, unknown>): Promise<string> {
  const language = languageOf(path);
  if (language === undefined) throw new NotAligned(null, "Этот язык не оформляется");
  const looks = Object.fromEntries(LOOKS.flatMap((name) => (name in settings ? [[name, settings[name]]] : [])));
  const { format } = await import("prettier/standalone");
  const run = async ({ parser, plugins }: Language, text: string) => {
    const options: Options = { ...looks, parser, filepath: path, endOfLine: "lf", plugins: await plugins() };
    return format(text, options);
  };
  if (language.parser !== "vue") return run(language, text).catch((failure) => Promise.reject(mistakeIn(text, failure)));
  return alignVue(text, run, language);
}

/**
 * A mistake in the script, the style or an expression of a Vue file is passed over in silence, and the rest is aligned
 * around it; the flag has Prettier tell of it. It counts the place within the block, so the block is found here.
 */
async function alignVue(text: string, run: (language: Language, text: string) => Promise<string>, vue: Language): Promise<string> {
  const flags = globalThis as { PRETTIER_DEBUG?: boolean };
  let failure: unknown;
  flags.PRETTIER_DEBUG = true;
  try {
    return await run(vue, text);
  } catch (caught) {
    failure = caught;
  } finally {
    delete flags.PRETTIER_DEBUG;
  }
  await run(vue, text).catch((caught) => Promise.reject(mistakeIn(text, caught)));
  for (const block of text.matchAll(/<(script|style)\b((?:"[^"]*"|'[^']*'|[^>"'])*)>([\s\S]*?)<\/\1\s*>/gi)) {
    const [whole, tag, attributes, code] = block;
    const lang = /(?:^|\s)lang\s*=\s*["']?([a-z]+)/i.exec(attributes)?.[1].toLowerCase();
    const language = BLOCKS[lang ?? (tag.toLowerCase() === "script" ? "js" : "css")];
    const start = block.index + whole.indexOf(">", 1 + tag.length + attributes.length) + 1;
    if (language !== undefined) await run(language, code).catch((caught) => Promise.reject(mistakeIn(code, caught, start)));
  }
  throw new NotAligned(expressionIn(text, failure), messageOf(failure));
}

type Failure = { message?: unknown; loc?: { start?: { line: number; column: number } }; codeFrame?: unknown };

const messageOf = (failure: unknown) => String((failure as Failure)?.message ?? failure).split("\n")[0];

/** The failure with the offset of its place, told by line and column of `text`, which begins at `start` of the file. */
function mistakeIn(text: string, failure: unknown, start = 0): NotAligned {
  const at = (failure as Failure)?.loc?.start;
  if (at === undefined) return new NotAligned(null, messageOf(failure));
  const line = text.split("\n").slice(0, at.line - 1).reduce((sum, before) => sum + before.length + 1, 0);
  return new NotAligned(start + Math.min(line + Math.max(0, at.column - 1), text.length), messageOf(failure));
}

/** Where the expression of a Vue template stands that Prettier quotes in its failure, or the template itself. */
function expressionIn(text: string, failure: unknown): number {
  const template = Math.max(0, text.indexOf("<template"));
  const quoted = /^>\s*\d+ \| (.*)$/m.exec(String((failure as Failure)?.codeFrame ?? ""))?.[1].trim();
  const at = quoted ? text.indexOf(quoted, template) : -1;
  return at < 0 ? template : at;
}
