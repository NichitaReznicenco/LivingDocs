import { useEffect, useRef, useState } from "react";

import { DocumentSource, documentSource, DocumentView, errorMessage, readableText, restoreVersion, saveDocument } from "./api";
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

/**
 * What the last save or return of a version said: written, refused as the file changed on disk (`sha256` is its hash
 * now), gone, or failed.
 */
export type SaveNotice =
  | { kind: "saved" }
  | { kind: "restored" }
  | { kind: "changed"; sha256: string }
  | { kind: "not_restored" }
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
 * `laidOut` tells whether the text is shown to be read now, null for a file never shown so. `onSaved` hears of each time
 * the file is written.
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
  /** Whether another text is on its way in the place of this one: what is typed now would be gone with it. */
  const [replacing, setReplacing] = useState(false);
  const read: Read = view !== null && kept.of === view ? kept.read : { state: "reading" };
  const source = read.state === "open" ? read.source : null;
  const dirty = source !== null && draft.text !== source.text;
  /**
   * The text of the last key: React draws it a moment later, as it takes no event of the editor's shadow root for one that
   * cannot wait, and Ctrl+S or Esc may come sooner.
   */
  const typed = useRef("");
  const unsaved = () => source !== null && typed.current !== source.text;

  /** The hash of the file as the window knows it, told at once: what follows a save does not wait for the next render. */
  const base = useRef<string | null>(null);
  const restored = useRef(false);
  const dirtyNow = useRef(dirty);
  dirtyNow.current = dirty;
  const rereadsDone = useRef(0);
  useEffect(() => {
    if (view === null) return;
    const askedAgain = rereads !== rereadsDone.current;
    rereadsDone.current = rereads;
    if (dirtyNow.current && !askedAgain) return setReplacing(false);
    const tell = (next: Read) => setKept({ of: view, read: next });
    if (root === null || held) {
      setReplacing(false);
      tell({ state: "refused", reason: held ? HELD_IN_TAB : null });
      return;
    }
    let live = true;
    documentSource(root, view.path)
      .then((source) => {
        if (!live) return;
        base.current = source.sha256;
        tell({ state: "open", source, reads: rereads });
        typed.current = source.text;
        setDraft({ text: source.text, quote: quoteIn(source.text, view) });
        const shown = withLf(view.before + (view.marked ?? "") + view.after);
        setReadable((before) => (askedAgain ? { ...before, of: null } : { of: shown === source.text ? shown : null, text: shown }));
        setNotice(restored.current ? { kind: "restored" } : null);
        restored.current = false;
        setReplacing(false);
      })
      .catch((failure) => {
        if (!live) return;
        restored.current = false;
        setReplacing(false);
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

  /** Writes the text while the file still hashes to `over`; true once it is on disk. What is typed meanwhile stays. */
  async function save(over = base.current): Promise<boolean> {
    if (!unsaved()) return true;
    wanted.current = saving;
    if (saving || replacing || held || root === null || view === null || over === null) return false;
    const sent = typed.current;
    setSaving(true);
    setNotice(null);
    try {
      const outcome = await saveDocument(root, view.path, sent, over);
      if (outcome.state !== "saved") {
        setNotice(outcome.state === "changed" ? { kind: "changed", sha256: outcome.sha256 } : { kind: "missing" });
        return false;
      }
      base.current = outcome.sha256;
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

  /** Has the app write a version over the original, whatever is typed here, and reads it anew; true once it is back. */
  async function restore(version: string): Promise<boolean> {
    if (saving || replacing || held || root === null || view === null || base.current === null) return false;
    setSaving(true);
    setReplacing(true);
    setNotice(null);
    let back = false;
    try {
      const outcome = await restoreVersion(root, view.path, version, base.current);
      if (outcome.state !== "saved") {
        setNotice({ kind: outcome.state === "changed" ? "not_restored" : "missing" });
        return false;
      }
      back = true;
      restored.current = true;
      setRereads((count) => count + 1);
      onSaved();
      return true;
    } catch (failure) {
      setNotice({ kind: "failed", message: errorMessage(failure) });
      return false;
    } finally {
      setSaving(false);
      if (!back) setReplacing(false);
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
    replacing,
    notice,
    save,
    restore,
    type: (text: string, shift: Shift) => {
      typed.current = text;
      setDraft(({ quote }) => ({ text, quote: quote && shifted(quote, shift) }));
      setNotice((now) => (now?.kind === "saved" || now?.kind === "restored" ? null : now));
    },
    /** Lets the edits go and reads the file from disk again. */
    readAgain: () => {
      setReplacing(true);
      setRereads((count) => count + 1);
    },
  };
}
