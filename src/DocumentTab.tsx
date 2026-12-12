import { useEffect, useId, useRef, useState } from "react";

import {
  DiffBlock,
  DocumentSource,
  documentChanges,
  documentSource,
  errorMessage,
  projectFeed,
  saveDocument,
} from "./api";
import { lineCount } from "./DraftModal";
import { MarkdownText, headingsOf } from "./MarkdownText";

type Loaded = { state: "loading" } | { state: "shown"; source: DocumentSource } | { state: "failed"; message: string };
type Mode = "view" | "edit" | "changes";
/** What the last save said: written, refused as the file changed on disk (`sha256` is its hash now), gone, or failed. */
type Notice = { kind: "saved" } | { kind: "changed"; sha256: string } | { kind: "missing" } | { kind: "failed"; message: string };

const MODES: [Mode, string][] = [
  ["view", "Просмотр"],
  ["edit", "Правка"],
  ["changes", "Изменения"],
];

const INLINE_MARKS = /\*\*|`/g;
const MISSING = "Файл не найден";
/** The pause after typing before the changes are counted again. */
const CHANGES_PAUSE_MS = 400;

/** What changes against the file on disk: what stays folded, each line added or removed with its sign. */
function ChangesView({ blocks }: { blocks: DiffBlock[] }) {
  return (
    <div className="doc-changes">
      {blocks.map((block, index) =>
        block.kind === "unchanged" ? (
          <details key={index} className="doc-diff-same">
            <summary>без изменений · {lineCount(block.lines.length)}</summary>
            <pre>{block.lines.join("\n")}</pre>
          </details>
        ) : (
          <section key={index} aria-label={block.kind === "added" ? "Добавлено" : "Удалено"} className={`doc-diff doc-diff--${block.kind}`}>
            {block.lines.map((line, lineIndex) => (
              <div key={lineIndex} className="doc-diff-line">
                <span aria-hidden="true" className="doc-diff-sign">
                  {block.kind === "added" ? "+" : "−"}
                </span>
                {line}
              </div>
            ))}
          </section>
        ),
      )}
    </div>
  );
}

const countLines = (blocks: DiffBlock[], kind: DiffBlock["kind"]) =>
  blocks.filter((block) => block.kind === kind).reduce((sum, block) => sum + block.lines.length, 0);

/** Whether the feed, read anew, no longer lists the document: then its file is gone, not merely refused. */
async function goneFromFeed(root: string, path: string): Promise<boolean> {
  try {
    const items = await projectFeed(root);
    return !items.some((item) => item.kind === "document" && item.path === path);
  } catch {
    return false;
  }
}

/**
 * A project document in a tab of the middle column: the outline of its Markdown headings on the left, and on the right
 * the laid-out text («Просмотр») or its markdown in a field («Правка»). The file is read whole as it lies on disk when
 * the tab opens and again each time `read` grows; a text already shown stays until the new one comes, so the place in it
 * holds. A file it cannot read is told by `onFailed`, so the window reads the feed again, and named «Файл не найден» once
 * the feed no longer lists it.
 */
export function DocumentTab({
  root,
  path,
  read = 0,
  onFailed,
  onDirty,
  onSaver,
}: {
  root: string;
  path: string;
  read?: number;
  onFailed?: () => void;
  /** Hears whether the tab holds edits not saved, and `false` once it is gone. */
  onDirty?: (dirty: boolean) => void;
  /** Gets the tab's own save, for the window to call before it closes the tab; null once the tab is gone. */
  onSaver?: (save: (() => Promise<boolean>) | null) => void;
}) {
  const [loaded, setLoaded] = useState<Loaded>({ state: "loading" });
  /** The text being edited; null while it is the file's own. */
  const [draft, setDraft] = useState<string | null>(null);
  const [mode, setMode] = useState<Mode>("view");
  /** The changes counted for `text`, which may lag behind what is typed by the pause. */
  const [changes, setChanges] = useState<{ text: string; blocks: DiffBlock[] } | null>(null);
  const anchors = useId();
  const onFailedRef = useRef(onFailed);
  onFailedRef.current = onFailed;
  const [notice, setNotice] = useState<Notice | null>(null);
  const [saving, setSaving] = useState(false);
  /** «Перечитать с диска» asked this many times: each reads the file again, dropping the edits. */
  const [rereads, setRereads] = useState(0);
  const field = useRef<HTMLTextAreaElement>(null);
  const onDirtyRef = useRef(onDirty);
  onDirtyRef.current = onDirty;
  const diskText = loaded.state === "shown" ? loaded.source.text : null;
  const text = draft ?? diskText;
  const dirty = draft !== null && draft !== diskText;

  useEffect(() => {
    onDirtyRef.current?.(dirty);
  }, [dirty]);
  useEffect(() => () => onDirtyRef.current?.(false), []);

  /**
   * Writes the edits while the file still hashes to `base`; true once they are on disk. Text typed while it goes stays
   * an edit of the saved file.
   */
  async function save(base: string): Promise<boolean> {
    if (draft === null) return true;
    if (loaded.state !== "shown") return false;
    const sent = draft;
    const shownPath = loaded.source.path;
    setSaving(true);
    setNotice(null);
    try {
      const outcome = await saveDocument(root, path, sent, base);
      if (outcome.state === "saved") {
        setLoaded({ state: "shown", source: { path: shownPath, text: sent, sha256: outcome.sha256 } });
        setDraft((current) => (current === sent ? null : current));
        setNotice({ kind: "saved" });
        return true;
      }
      if (outcome.state === "changed") setNotice({ kind: "changed", sha256: outcome.sha256 });
      else {
        setNotice({ kind: "missing" });
        onFailedRef.current?.();
      }
      return false;
    } catch (failure) {
      setNotice({ kind: "failed", message: errorMessage(failure) });
      return false;
    } finally {
      setSaving(false);
    }
  }

  function revert() {
    setDraft(null);
    setNotice(null);
  }

  function readAgain() {
    revert();
    setRereads((count) => count + 1);
  }

  const saveNow = useRef<() => Promise<boolean>>(async () => true);
  saveNow.current = () => (loaded.state === "shown" ? save(loaded.source.sha256) : Promise.resolve(draft === null));
  const onSaverRef = useRef(onSaver);
  onSaverRef.current = onSaver;
  useEffect(() => {
    onSaverRef.current?.(() => saveNow.current());
    return () => onSaverRef.current?.(null);
  }, []);

  useEffect(() => {
    if (!dirty || text === null) {
      setChanges(null);
      return;
    }
    let cancelled = false;
    const timer = setTimeout(() => {
      documentChanges(root, path, text)
        .then((blocks) => {
          if (!cancelled) setChanges({ text, blocks });
        })
        .catch(() => {});
    }, CHANGES_PAUSE_MS);
    return () => {
      cancelled = true;
      clearTimeout(timer);
    };
  }, [root, path, dirty, text]);

  /** The text read and the edits as of the last render, for a read that comes back later. */
  const shownNow = useRef({ loaded, draft });
  shownNow.current = { loaded, draft };

  /**
   * A read again while edits stand neither replaces the text they were made on nor its hash, the base a save is checked
   * against: a file changed since or gone is told, and the edits stay.
   */
  useEffect(() => {
    let cancelled = false;
    const editing = () => {
      const { loaded: before, draft: edits } = shownNow.current;
      return before.state === "shown" && edits !== null && edits !== before.source.text ? before.source : null;
    };
    setLoaded((before) => (before.state === "shown" ? before : { state: "loading" }));
    documentSource(root, path)
      .then((source) => {
        if (cancelled) return;
        const editedOn = editing();
        if (editedOn === null) {
          setLoaded({ state: "shown", source });
          setDraft(null);
        } else if (source.sha256 !== editedOn.sha256) setNotice({ kind: "changed", sha256: source.sha256 });
      })
      .catch(async (failure) => {
        if (cancelled) return;
        onFailedRef.current?.();
        const gone = await goneFromFeed(root, path);
        if (cancelled) return;
        if (editing() !== null) setNotice(gone ? { kind: "missing" } : { kind: "failed", message: errorMessage(failure) });
        else setLoaded({ state: "failed", message: gone ? MISSING : errorMessage(failure) });
      });
    return () => {
      cancelled = true;
    };
  }, [root, path, read, rereads]);

  if (loaded.state === "loading") return <p className="modal-note">Открываю…</p>;
  if (loaded.state === "failed") {
    return (
      <p role="alert" className="error">
        {loaded.message}
      </p>
    );
  }

  const shownText = text ?? loaded.source.text;
  const counted = dirty && changes !== null ? changes.blocks : null;
  const modeLabel = (name: Mode, label: string) =>
    name === "changes" && counted !== null ? `${label} · +${countLines(counted, "added")} −${countLines(counted, "removed")}` : label;
  const headings = headingsOf(shownText);
  const headingId = (index: number) => `${anchors}-${index}`;

  /** In the view, scrolls to the heading; in the field, puts the caret on its line and brings it near the top. */
  function goToHeading(index: number) {
    if (mode !== "edit") {
      document.getElementById(headingId(index))?.scrollIntoView({ block: "start", behavior: "smooth" });
      return;
    }
    const box = field.current;
    if (box === null) return;
    const lines = shownText.split("\n");
    const { line } = headings[index];
    const offset = lines.slice(0, line).reduce((sum, before) => sum + before.length + 1, 0);
    box.focus();
    box.setSelectionRange(offset, offset);
    box.scrollTop = Math.max(0, (box.scrollHeight * line) / lines.length - box.clientHeight / 4);
  }
  return (
    <div className="doc-view">
      {headings.length > 0 && (
        <nav aria-label="Оглавление" className="doc-outline">
          {headings.map((heading, index) => (
            <button
              key={index}
              type="button"
              className={`doc-outline-item doc-outline-item--${heading.level}`}
              onClick={() => goToHeading(index)}
            >
              {heading.text.replace(INLINE_MARKS, "")}
            </button>
          ))}
        </nav>
      )}
      <div className="doc-main">
        <div className="doc-toolbar">
          <div role="radiogroup" aria-label="Режим документа" className="segmented segmented--three doc-modes">
            {MODES.map(([name, label]) => (
              <button
                key={name}
                type="button"
                role="radio"
                aria-checked={mode === name}
                className="segmented-item"
                onClick={() => setMode(name)}
              >
                {modeLabel(name, label)}
              </button>
            ))}
          </div>
          <span className="doc-status">{dirty && "● не сохранено"}</span>
          {dirty && (
            <button type="button" className="button-quiet" onClick={revert}>
              Отменить правки
            </button>
          )}
          <button
            type="button"
            className="button-primary"
            disabled={!dirty || saving}
            onClick={() => void save(loaded.source.sha256)}
          >
            Сохранить
          </button>
        </div>
        {notice?.kind === "saved" && (
          <p role="status" className="doc-notice">
            Сохранено в {loaded.source.path}
          </p>
        )}
        {notice?.kind === "changed" && (
          <div className="doc-notice doc-notice--warn">
            <p role="alert">Файл изменился на диске — правки не сохранены</p>
            <button type="button" className="button-quiet" onClick={readAgain}>
              Перечитать с диска
            </button>
            <button type="button" className="button-quiet" disabled={saving} onClick={() => void save(notice.sha256)}>
              Всё равно сохранить
            </button>
          </div>
        )}
        {(notice?.kind === "missing" || notice?.kind === "failed") && (
          <p role="alert" className="error doc-notice">
            {notice.kind === "missing" ? MISSING : notice.message}
          </p>
        )}
        {mode === "view" && (
          <article className="doc-text">
            <MarkdownText text={shownText} headingId={headingId} />
          </article>
        )}
        {mode === "edit" && (
          <textarea
            ref={field}
            aria-label="Текст документа"
            className="doc-editor"
            spellCheck={false}
            value={shownText}
            onChange={(event) => {
              setDraft(event.target.value);
              setNotice((current) => (current?.kind === "saved" ? null : current));
            }}
          />
        )}
        {mode === "changes" && (
          <div className="doc-text">
            {!dirty ? (
              <p className="doc-note">Правок нет — документ совпадает с файлом на диске</p>
            ) : changes === null || changes.text !== shownText ? (
              <p className="modal-note">Считаю разницу…</p>
            ) : (
              <ChangesView blocks={changes.blocks} />
            )}
          </div>
        )}
      </div>
    </div>
  );
}
