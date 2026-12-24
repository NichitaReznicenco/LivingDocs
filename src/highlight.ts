import { useEffect, useState } from "react";
import { createHighlighterCore, HighlighterCore, ThemedToken } from "shiki/core";
import { createJavaScriptRegexEngine } from "shiki/engine/javascript";

/** The grammars the window knows, by file extension; any other file is shown as plain text. */
const LANGUAGES: Record<string, string> = {
  rs: "rust",
  ts: "typescript",
  mts: "typescript",
  cts: "typescript",
  tsx: "tsx",
  js: "javascript",
  mjs: "javascript",
  cjs: "javascript",
  jsx: "jsx",
  json: "json",
  toml: "toml",
  css: "css",
  yml: "yaml",
  yaml: "yaml",
  md: "markdown",
  markdown: "markdown",
  html: "html",
  htm: "html",
};

/** The grammar for the file at `path`, or null when the window has none for it. */
export function languageOf(path: string): string | null {
  const extension = /\.([a-z0-9]+)$/i.exec(path)?.[1]?.toLowerCase();
  return extension === undefined ? null : (LANGUAGES[extension] ?? null);
}

/** Past this the highlighter would hold the window for seconds, so such a file (a lock file) is shown plain. */
const MOST_CHARACTERS = 300_000;
const MOST_LINES = 5_000;

export function tooLarge(text: string): boolean {
  if (text.length > MOST_CHARACTERS) return true;
  let lines = 1;
  for (let at = text.indexOf("\n"); at >= 0 && lines <= MOST_LINES; at = text.indexOf("\n", at + 1)) lines++;
  return lines > MOST_LINES;
}

let loading: Promise<HighlighterCore> | null = null;

/**
 * One highlighter for the whole window, made on first use. Its regular expressions run in JavaScript, not WebAssembly,
 * which the app's content security policy does not allow.
 */
function highlighter(): Promise<HighlighterCore> {
  loading ??= createHighlighterCore({
    themes: [import("@shikijs/themes/github-light"), import("@shikijs/themes/github-dark")],
    langs: [
      import("@shikijs/langs/rust"),
      import("@shikijs/langs/typescript"),
      import("@shikijs/langs/tsx"),
      import("@shikijs/langs/javascript"),
      import("@shikijs/langs/jsx"),
      import("@shikijs/langs/json"),
      import("@shikijs/langs/toml"),
      import("@shikijs/langs/css"),
      import("@shikijs/langs/yaml"),
      import("@shikijs/langs/markdown"),
      import("@shikijs/langs/html"),
    ],
    engine: createJavaScriptRegexEngine(),
  });
  return loading;
}

/**
 * The tokens of `text` in `language`, line by line, each with its light colour and its dark one as `--shiki-dark`;
 * null until the highlighter is ready, for no language, or when it fails, so the text is shown plain meanwhile.
 */
export function useTokens(text: string, language: string | null): ThemedToken[][] | null {
  const [done, setDone] = useState<{ text: string; language: string; tokens: ThemedToken[][] } | null>(null);

  useEffect(() => {
    if (language === null || tooLarge(text)) return;
    let live = true;
    highlighter()
      .then((ready) => {
        if (!live) return;
        const { tokens } = ready.codeToTokens(text, {
          lang: language,
          themes: { light: "github-light", dark: "github-dark" },
          defaultColor: "light",
        });
        setDone({ text, language, tokens });
      })
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [text, language]);

  return done !== null && done.text === text && done.language === language ? done.tokens : null;
}
