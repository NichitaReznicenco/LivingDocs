import { useEffect, useId, useLayoutEffect, useRef, useState } from "react";

import {
  DiffBlock,
  DocumentSource,
  documentChanges,
  documentSource,
  errorMessage,
  projectFeed,
  saveDocument,
} from "./api";
import { DEEPEST_SECTION, Section, editedSections, sectionsOf } from "./documentSections";
import { lineCount } from "./DraftModal";
import { MarkdownText, headingsOf } from "./MarkdownText";

type Loaded = { state: "loading" } | { state: "shown"; source: DocumentSource } | { state: "failed"; message: string };
/** «edit» is the whole file in one field, «Править весь файл»; a section is edited in its place in the view. */
type Mode = "view" | "edit" | "changes";
/** What the last save said: written, refused as the file changed on disk (`sha256` is its hash now), gone, or failed. */
type Notice = { kind: "saved" } | { kind: "changed"; sha256: string } | { kind: "missing" } | { kind: "failed"; message: string };
/** The section edited in its own field: the part of the text the field holds, and the name it was opened under. */
type OpenSection = { start: number; end: number; title: string };

const MODES: [Mode, string][] = [
  ["view", "Просмотр"],
  ["changes", "Изменения"],
];

const INLINE_MARKS = /\*\*|`/g;
const MISSING = "Файл не найден";
const INTRO = "Вступление";
/** The line breaks a section ends with stay out of its field, so text typed at its end never runs into the next heading. */
const TRAILING_BREAKS = /(?:\r?\n)+$/;
const EDITED_MARK = " ●";
const FIELD_MIN_ROWS = 3;
/** The pause after typing before the changes are counted again. */
const CHANGES_PAUSE_MS = 400;

const plain = (heading: string) => heading.replace(INLINE_MARKS, "");
const isBlank = (text: string) => text.trim() === "";

/**
 * The sections of `text` laid out one by one, each with its «Правка»: a heading's section, or the file's own
 * introduction when it holds text. `offset` is where `text` starts in the file, `headingsBefore` how many headings
 * stand before it, so the anchors and the parts handed to `onEdit` count in the whole file.
 */
function SectionViews({
  text,
  offset,
  headingsBefore,
  headingId,
  introId,
  onEdit,
}: {
  text: string;
  offset: number;
  headingsBefore: number;
  headingId: (index: number) => string;
  introId: string;
  onEdit: (section: Section, title: string) => void;
}) {
  let headings = headingsBefore;
  return (
    <>
      {sectionsOf(text).map((section) => {
        const first = headings;
        headings += headingsOf(section.text).length;
        const start = offset + section.start;
        const intro = section.heading === null && start === 0;
        const editable = section.heading !== null || (intro && !isBlank(section.text));
        const title = section.heading === null ? INTRO : plain(section.heading.text);
        return (
          <div key={start} id={intro ? introId : undefined} className={intro ? "doc-section doc-section--intro" : "doc-section"}>
            {editable && (
              <button
                type="button"
                className="doc-section-edit"
                aria-label={`Правка раздела «${title}»`}
                onClick={() => onEdit({ ...section, start }, title)}
              >
                Правка
              </button>
            )}
            <MarkdownText text={section.text} headingId={(index) => headingId(first + index)} />
          </div>
        );
      })}
    </>
  );
}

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
 * A project document in a tab of the middle column: the outline of its Markdown headings on the left, edited sections
 * marked, and on the right the laid-out text («Просмотр»), where «Правка» opens one section's markdown in its place, or
 * the whole file's markdown in one field («Править весь файл»). Either edits the one draft of the whole file, which a
 * save writes and «Изменения» compares with the disk. The file is read whole as it lies on disk when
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
  const [openSection, setOpenSection] = useState<OpenSection | null>(null);
  const sectionField = useRef<HTMLTextAreaElement>(null);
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
   * The section's field grows with its text, wrapped lines too, so the section reads whole without its own scroll. It is
   * measured collapsed, which may pull the view's scroll up, so the view's place is put back.
   */
  useLayoutEffect(() => {
    const box = sectionField.current;
    if (box === null) return;
    const view = box.closest(".doc-text");
    const place = view?.scrollTop ?? 0;
    const borders = box.offsetHeight - box.clientHeight;
    box.style.height = "auto";
    box.style.height = `${box.scrollHeight + borders}px`;
    if (view !== null) view.scrollTop = place;
  }, [openSection, text]);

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
    setOpenSection(null);
  }

  function showMode(next: Mode) {
    setMode(next);
    setOpenSection(null);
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
          const { loaded: before } = shownNow.current;
          if (before.state !== "shown" || before.source.text !== source.text) setOpenSection(null);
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
  const introId = `${anchors}-intro`;
  const sections = sectionsOf(shownText);
  const edited = dirty ? editedSections(loaded.source.text, shownText) : sections.map(() => false);
  const intro = sections[0]?.heading === null && !isBlank(sections[0].text);
  /** Each heading's mark: a heading `#`–`###` heads the next section with a heading, deeper ones head none. */
  const headedSections = sections.flatMap((section, index) => (section.heading === null ? [] : [index]));
  let heads = 0;
  const headingEdited = headings.map((heading) => heading.level <= DEEPEST_SECTION && edited[headedSections[heads++]]);
  const openText = openSection === null ? "" : shownText.slice(openSection.start, openSection.end);

  function editSection(section: Section, title: string) {
    const kept = section.text.replace(TRAILING_BREAKS, "");
    setOpenSection({ start: section.start, end: section.start + kept.length, title });
  }

  function typeInSection(open: OpenSection, value: string) {
    setDraft(shownText.slice(0, open.start) + value + shownText.slice(open.end));
    setOpenSection({ ...open, end: open.start + value.length });
    setNotice((current) => (current?.kind === "saved" ? null : current));
  }

  /**
   * In the view, scrolls to the heading, or to the open field when the heading is in it; in the whole file's field, puts
   * the caret on its line and brings it near the top. `null` is the introduction, at the very start.
   */
  function goToHeading(index: number | null) {
    if (mode !== "edit") {
      const target = document.getElementById(index === null ? introId : headingId(index)) ?? sectionField.current;
      target?.scrollIntoView({ block: "start", behavior: "smooth" });
      return;
    }
    const box = field.current;
    if (box === null) return;
    const lines = shownText.split("\n");
    const line = index === null ? 0 : headings[index].line;
    const offset = lines.slice(0, line).reduce((sum, before) => sum + before.length + 1, 0);
    box.focus();
    box.setSelectionRange(offset, offset);
    box.scrollTop = Math.max(0, (box.scrollHeight * line) / lines.length - box.clientHeight / 4);
  }

  const sectionViews = (text: string, offset: number, headingsBefore: number) => (
    <SectionViews
      text={text}
      offset={offset}
      headingsBefore={headingsBefore}
      headingId={headingId}
      introId={introId}
      onEdit={editSection}
    />
  );
  return (
    <div className="doc-view">
      {(intro || headings.length > 0) && (
        <nav aria-label="Оглавление" className="doc-outline">
          {intro && (
            <button type="button" className="doc-outline-item" onClick={() => goToHeading(null)}>
              {INTRO}
              {edited[0] && EDITED_MARK}
            </button>
          )}
          {headings.map((heading, index) => (
            <button
              key={index}
              type="button"
              className={`doc-outline-item doc-outline-item--${heading.level}`}
              onClick={() => goToHeading(index)}
            >
              {plain(heading.text)}
              {headingEdited[index] && EDITED_MARK}
            </button>
          ))}
        </nav>
      )}
      <div className="doc-main">
        <div className="doc-toolbar">
          <div role="radiogroup" aria-label="Режим документа" className="segmented doc-modes">
            {MODES.map(([name, label]) => (
              <button
                key={name}
                type="button"
                role="radio"
                aria-checked={mode === name}
                className="segmented-item"
                onClick={() => showMode(name)}
              >
                {modeLabel(name, label)}
              </button>
            ))}
          </div>
          <button
            type="button"
            aria-pressed={mode === "edit"}
            className="button-quiet doc-whole-file"
            onClick={() => showMode(mode === "edit" ? "view" : "edit")}
          >
            Править весь файл
          </button>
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
            {openSection === null ? (
              sectionViews(shownText, 0, 0)
            ) : (
              <>
                {sectionViews(shownText.slice(0, openSection.start), 0, 0)}
                <div key={openSection.start} className="doc-section doc-section--open">
                  <textarea
                    ref={sectionField}
                    aria-label={`Раздел «${openSection.title}»`}
                    className="doc-section-field"
                    spellCheck={false}
                    autoFocus
                    rows={FIELD_MIN_ROWS}
                    value={openText}
                    onChange={(event) => typeInSection(openSection, event.target.value)}
                  />
                  <button type="button" className="button-quiet doc-section-done" onClick={() => setOpenSection(null)}>
                    Готово
                  </button>
                </div>
                {sectionViews(
                  shownText.slice(openSection.end),
                  openSection.end,
                  headingsOf(shownText.slice(0, openSection.end)).length,
                )}
              </>
            )}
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
