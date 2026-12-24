import { useEffect, useRef, useState } from "react";

import { DocumentSource, documentSource, DocumentView, errorMessage, readableText, saveDocument } from "./api";
import { Mark, Shift, shifted } from "./marks";

/** What a line that looks like a secret is shown as, the way the app cuts it out of a file it opens. */
const CUT_LINE = "[строка вырезана: похожа на секрет]";
export const HELD_IN_TAB = "файл открыт с несохранёнными правками во вкладке. Сохраните или отмените их там";
/** The pause after typing before the text is made ready to be read. */
const READ_PAUSE_MS = 300;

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

/**
 * The file of an opened window as it is typed there: read whole from disk, edited in the window alone, and written back
 * only while the disk holds what was read. `root` is null for what is no file of the project. `held` tells that the same
 * document has edits not saved in its tab: it is only read here then, but what was typed here before stays, unsaved.
 * `laidOut` tells whether the text is shown to be read now, null for a file never shown so. `onSaved` hears of each save.
 */
export function useFileEdit(
  root: string | null,
  view: DocumentView | null,
  held: boolean,
  laidOut: boolean | null,
  onSaved: () => void,
) {
  /** What was read, and of which opened file: it tells nothing of another one. */
  const [kept, setKept] = useState<{ of: DocumentView | null; read: Read }>({ of: null, read: { state: "reading" } });
  const [draft, setDraft] = useState<Draft>({ text: "", quote: null });
  /** The text as it is shown to be read, its secrets cut out by the app, and the typed text it was made of. */
  const [readable, setReadable] = useState<{ of: string | null; text: string }>({ of: null, text: "" });
  const [notice, setNotice] = useState<SaveNotice | null>(null);
  const [saving, setSaving] = useState(false);
  const [rereads, setRereads] = useState(0);
  const read: Read = view !== null && kept.of === view ? kept.read : { state: "reading" };
  const source = read.state === "open" ? read.source : null;
  const dirty = source !== null && draft.text !== source.text;
  /**
   * The text of the last key: React draws it a moment later, as it takes no event of the editor's shadow root for one that
   * cannot wait, and Ctrl+S or Esc may come sooner.
   */
  const typed = useRef("");
  const unsaved = () => source !== null && typed.current !== source.text;

  const dirtyNow = useRef(dirty);
  dirtyNow.current = dirty;
  const rereadsDone = useRef(0);
  useEffect(() => {
    if (view === null) return;
    const askedAgain = rereads !== rereadsDone.current;
    rereadsDone.current = rereads;
    if (dirtyNow.current && !askedAgain) return;
    const tell = (next: Read) => setKept({ of: view, read: next });
    if (root === null || held) {
      tell({ state: "refused", reason: held ? HELD_IN_TAB : null });
      return;
    }
    let live = true;
    documentSource(root, view.path)
      .then((source) => {
        if (!live) return;
        tell({ state: "open", source, reads: rereads });
        typed.current = source.text;
        setDraft({ text: source.text, quote: quoteIn(source.text, view) });
        const shown = withLf(view.before + (view.marked ?? "") + view.after);
        setReadable((before) => (askedAgain ? { ...before, of: null } : { of: shown === source.text ? shown : null, text: shown }));
        setNotice(null);
      })
      .catch((failure) => {
        if (!live) return;
        const message = errorMessage(failure);
        const reason = message.startsWith(`${view.path}: `) ? message.slice(view.path.length + 2) : message;
        if (askedAgain) setNotice({ kind: "failed", message });
        else tell({ state: "refused", reason });
      });
    return () => {
      live = false;
    };
  }, [root, view, held, rereads]);

  /** Until the app has cut the secrets out of the typed text, the text it cut before stays: a new secret is never shown. */
  const toCut = source !== null && laidOut !== null && readable.of !== draft.text ? draft.text : null;
  useEffect(() => {
    if (toCut === null) return;
    let live = true;
    const pause = window.setTimeout(
      () => {
        readableText(toCut)
          .then((text) => live && setReadable({ of: toCut, text }))
          .catch((failure) => live && setNotice({ kind: "failed", message: errorMessage(failure) }));
      },
      laidOut ? 0 : READ_PAUSE_MS,
    );
    return () => {
      live = false;
      window.clearTimeout(pause);
    };
  }, [toCut, laidOut]);

  /** A save asked for while another goes waits for it, and is made if that one went through. */
  const wanted = useRef(false);

  /** Writes the text while the file still hashes to `base`; true once it is on disk. What is typed meanwhile stays. */
  async function save(base = source?.sha256): Promise<boolean> {
    if (!unsaved()) return true;
    wanted.current = saving;
    if (saving || held || root === null || view === null || base === undefined) return false;
    const sent = typed.current;
    setSaving(true);
    setNotice(null);
    try {
      const outcome = await saveDocument(root, view.path, sent, base);
      if (outcome.state !== "saved") {
        setNotice(outcome.state === "changed" ? { kind: "changed", sha256: outcome.sha256 } : { kind: "missing" });
        return false;
      }
      const written = { path: view.path, text: sent, sha256: outcome.sha256 };
      setKept((now) => (now.of === view && now.read.state === "open" ? { of: view, read: { ...now.read, source: written } } : now));
      setNotice({ kind: "saved" });
      onSaved();
      return true;
    } catch (failure) {
      setNotice({ kind: "failed", message: errorMessage(failure) });
      return false;
    } finally {
      setSaving(false);
    }
  }

  useEffect(() => {
    if (saving || !wanted.current) return;
    wanted.current = false;
    if (notice?.kind === "saved") void save();
  }, [saving]);

  return {
    read,
    source,
    text: draft.text,
    quote: draft.quote,
    readable: readable.text,
    readableQuote: view === null || readable.text === draft.text ? draft.quote : quoteIn(readable.text, view),
    dirty,
    unsaved,
    saving,
    notice,
    save,
    type: (text: string, shift: Shift) => {
      typed.current = text;
      setDraft(({ quote }) => ({ text, quote: quote && shifted(quote, shift) }));
      setNotice((now) => (now?.kind === "saved" ? null : now));
    },
    /** Lets the edits go and reads the file from disk again. */
    readAgain: () => setRereads((count) => count + 1),
  };
}
