import { useEffect, useState } from "react";

import { DocumentSource, documentSource, DocumentView, errorMessage, saveDocument } from "./api";
import { Mark, Shift, shifted } from "./marks";

/** What a line that looks like a secret is shown as, the way the app cuts it out of a file it opens. */
const CUT_LINE = "[строка вырезана: похожа на секрет]";
const HELD_IN_TAB = "файл открыт с несохранёнными правками во вкладке. Сохраните или отмените их там";

/**
 * Whether the file may be typed in: while it is read, not known; refused with the reason, which is null for what is no
 * file of the project; or its source as it lies on disk now, `reads` counting how many times it was read.
 */
type Read =
  | { state: "reading" }
  | { state: "refused"; reason: string | null }
  | { state: "open"; source: DocumentSource; reads: number };

/** What the last save said: written, refused as the file changed on disk (`sha256` is its hash now), gone, or failed. */
export type SaveNotice =
  | { kind: "saved" }
  | { kind: "changed"; sha256: string }
  | { kind: "missing" }
  | { kind: "failed"; message: string };

type Draft = { text: string; quote: Mark | null };

const withLf = (text: string) => text.replace(/\r\n/g, "\n");

/**
 * The cited fragment in `text`: of its several occurrences, the one nearest to where the opened file had it; around a
 * line cut out of it, its longest part.
 */
function quoteIn(text: string, { before, marked }: DocumentView): Mark | null {
  const parts = withLf(marked ?? "").split(CUT_LINE);
  const quote = parts.reduce((longest, part) => (part.trim().length > longest.length ? part.trim() : longest), "");
  if (quote === "") return null;
  const expected = withLf(before).length;
  let nearest = -1;
  for (let at = text.indexOf(quote); at >= 0; at = text.indexOf(quote, at + 1)) {
    if (nearest < 0 || Math.abs(at - expected) < Math.abs(nearest - expected)) nearest = at;
  }
  return nearest < 0 ? null : { start: nearest, end: nearest + quote.length };
}

/** The lines of the source the opened file does not have: those cut out of it as secrets. */
function linesCutOut(source: string, { before, marked, after }: DocumentView): ReadonlySet<string> {
  const shown = withLf(before + (marked ?? "") + after);
  if (shown === source) return new Set();
  const kept = new Set(shown.split("\n"));
  return kept.has(CUT_LINE) ? new Set(source.split("\n").filter((line) => !kept.has(line))) : new Set();
}

/**
 * The file of an opened window as it is typed there: read whole from disk, edited in the window alone, and written back
 * only while the disk holds what was read. `root` is null for what is no file of the project, `held` tells that the
 * same document has edits not saved in its tab.
 */
export function useFileEdit(root: string | null, view: DocumentView | null, held: boolean) {
  const path = view?.path ?? null;
  const [read, setRead] = useState<Read>({ state: "reading" });
  const [draft, setDraft] = useState<Draft>({ text: "", quote: null });
  const [cutOut, setCutOut] = useState<ReadonlySet<string>>(new Set());
  const [notice, setNotice] = useState<SaveNotice | null>(null);
  const [saving, setSaving] = useState(false);
  const [rereads, setRereads] = useState(0);

  useEffect(() => {
    if (path === null || view === null) return;
    if (root === null || held) {
      setRead({ state: "refused", reason: held ? HELD_IN_TAB : null });
      return;
    }
    let live = true;
    documentSource(root, path)
      .then((source) => {
        if (!live) return;
        setRead({ state: "open", source, reads: rereads });
        setDraft({ text: source.text, quote: quoteIn(source.text, view) });
        setCutOut(linesCutOut(source.text, view));
        setNotice(null);
      })
      .catch((failure) => {
        if (!live) return;
        const message = errorMessage(failure);
        if (rereads > 0) setNotice({ kind: "failed", message });
        else setRead({ state: "refused", reason: message.startsWith(`${path}: `) ? message.slice(path.length + 2) : message });
      });
    return () => {
      live = false;
    };
  }, [root, view, held, rereads]);

  const source = read.state === "open" ? read.source : null;
  const dirty = source !== null && draft.text !== source.text;

  /** Writes the text while the file still hashes to `base`; true once it is on disk. What is typed meanwhile stays. */
  async function save(base = source?.sha256): Promise<boolean> {
    if (!dirty) return true;
    if (saving || root === null || path === null || base === undefined) return false;
    const sent = draft.text;
    setSaving(true);
    setNotice(null);
    try {
      const outcome = await saveDocument(root, path, sent, base);
      if (outcome.state !== "saved") {
        setNotice(outcome.state === "changed" ? { kind: "changed", sha256: outcome.sha256 } : { kind: "missing" });
        return false;
      }
      setRead((now) => (now.state === "open" ? { ...now, source: { ...now.source, text: sent, sha256: outcome.sha256 } } : now));
      setNotice({ kind: "saved" });
      return true;
    } catch (failure) {
      setNotice({ kind: "failed", message: errorMessage(failure) });
      return false;
    } finally {
      setSaving(false);
    }
  }


  /** The text with the lines cut out of the opened file cut out again, where it is only read; with none, as it is typed. */
  const readable = cutOut.size === 0 ? draft.text : draft.text.split("\n").map((line) => (cutOut.has(line) ? CUT_LINE : line)).join("\n");

  return {
    read,
    source,
    text: draft.text,
    quote: draft.quote,
    readable,
    readableQuote: cutOut.size === 0 || view === null ? draft.quote : quoteIn(readable, view),
    dirty,
    saving,
    notice,
    save,
    type: (text: string, shift: Shift) => {
      setDraft(({ quote }) => ({ text, quote: quote && shifted(quote, shift) }));
      setNotice((now) => (now?.kind === "saved" ? null : now));
    },
    /** Lets the edits go and reads the file from disk again. */
    readAgain: () => setRereads((count) => count + 1),
  };
}

export type FileEdit = ReturnType<typeof useFileEdit>;
