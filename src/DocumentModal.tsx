import { createContext, Ref, RefObject, useContext, useEffect, useImperativeHandle, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";

import { DocumentView, OriginalVersion } from "./api";
import { UnsavedContext } from "./closing";
import { CodeEditor, EditorHandle } from "./CodeEditor";
import { ConfirmDialog } from "./ConfirmDialog";
import { HELD_IN_TAB, SaveNotice, useFileEdit } from "./fileEdit";
import { keepFocusInside } from "./focus";
import { tooLarge } from "./highlight";
import { SOURCE_NAMES } from "./kinds";
import { MarkdownView } from "./markdown";
import { Mark, ProblemsContext } from "./marks";
import { FloatingCards, PlaceCard, placeOf, ProblemsLine, ProblemsList, ProblemTicks, useHover, useProblems } from "./problems";
import { PlainView, SourceView } from "./sourceView";
import { useAlign } from "./useAlign";
import { isOriginal, useVersions, VersionChanges, VersionsList } from "./versions";

/**
 * What the dialog shows: the file once it is read, or why it could not be. `cited` is the citation it was opened from,
 * `root` the project a file is of: its problems are looked for there; without it the text is no file of a project.
 */
export type Opened =
  | { state: "loading"; title: string; cited: string | null }
  | { state: "shown"; view: DocumentView; cited: string | null; root?: string }
  | { state: "failed"; title: string; message: string };

/**
 * The project's documents open in tabs beside the chat, as the window tells: the paths of those with edits not saved,
 * and how to have the tab of a path read its file again.
 */
export const DocumentTabsContext = createContext<{ edited: ReadonlySet<string>; reread: (path: string) => void }>({
  edited: new Set(),
  reread: () => {},
});

/** Goes on with `then` at once, or once the person has saved the edits of the window or let them go. */
export type Leaving = (then: () => void) => void;

const MISSED_IN_FILE ="Файл изменился после синхронизации — фрагмент не найден.";
/** The report is quoted from the discussion materials, not from a sync. */
const MISSED_IN_REPORT = "Цитата не найдена в отчёте.";

/** How a Markdown file is shown: laid out as a document, as its source, or, an original with versions, as what they changed. */
type Look = "laid-out" | "source" | "changes";
const LOOKS: [Look, string][] = [
  ["laid-out", "Оформлено"],
  ["source", "Исходник"],
];
const CHANGES: [Look, string] = ["changes", "Изменения"];

const NO_MARKS: Mark[] = [];

/** A PDF, whole or one page of it: its text is what the app read from the pages. */
function isPdf(view: DocumentView): boolean {
  return view.page !== null || /\.pdf$/i.test(view.path);
}

/** A Markdown file as a whole, not a page of a PDF. */
function isMarkdown(view: DocumentView): boolean {
  return view.page === null && /\.(md|markdown)$/i.test(view.path);
}

/** The file's whole text, as the app sent it around the cited fragment. */
function fileText(view: DocumentView): string {
  return view.before + (view.marked ?? "") + view.after;
}

/** The cited fragment as a range of the file's text; none when nothing is marked. */
function marksOf(view: DocumentView): Mark[] {
  return view.marked === null ? [] : [{ start: view.before.length, end: view.before.length + view.marked.length }];
}

/** The file's path, with the page when one page of a PDF is shown. */
function viewTitle(view: DocumentView): string {
  return view.page === null ? view.path : `${view.path}, стр. ${view.page}`;
}

/** What became of the last save, when the person has to know or to choose. */
function SaveTrouble({
  notice,
  saving,
  onReadAgain,
  onSaveAnyway,
}: {
  notice: SaveNotice | null;
  saving: boolean;
  onReadAgain: () => void;
  onSaveAnyway: (base: string) => void;
}) {
  if (notice === null || notice.kind === "saved" || notice.kind === "restored") return null;
  if (notice.kind === "missing" || notice.kind === "failed") {
    return (
      <p role="alert" className="error modal-trouble">
        {notice.kind === "missing" ? "Файл не найден на диске — правки не сохранены" : notice.message}
      </p>
    );
  }
  return (
    <div className="modal-trouble modal-trouble--changed">
      <p role="alert">Файл изменился на диске — {notice.kind === "changed" ? "правки не сохранены" : "версия не возвращена"}</p>
      <button type="button" className="button-quiet" onClick={onReadAgain}>
        Перечитать
      </button>
      {notice.kind === "changed" && (
        <button type="button" className="button-quiet" disabled={saving} onClick={() => onSaveAnyway(notice.sha256)}>
          Всё равно сохранить
        </button>
      )}
    </div>
  );
}

/**
 * A project file over the window, the cited fragment marked and scrolled into view. The source of a text file is typed
 * in and saved by the button or Ctrl+S, its problems told as it is typed; a file the app does not write to is shown to
 * be read, with the reason. An original of the client has its versions beside it: each may be compared with it as it came
 * and brought back.
 * Esc, the close button and a click on the backdrop close it, after a question when edits are not saved; focus stays
 * inside until then and goes back where it was. `leaving` gets the same question for whoever is about to put another file
 * in its place.
 */
export function DocumentModal({ opened, onClose, leaving }: { opened: Opened; onClose: () => void; leaving?: Ref<Leaving> }) {
  const closeButton = useRef<HTMLButtonElement>(null);
  const dialog = useRef<HTMLDivElement>(null);
  const shownText = useRef<HTMLDivElement>(null);
  const [look, setLook] = useState<Look>("laid-out");
  const view = opened.state === "shown" ? opened.view : null;
  const root = opened.state === "shown" ? opened.root : undefined;
  const tabs = useContext(DocumentTabsContext);
  const laidOut = view !== null && isMarkdown(view) && look === "laid-out";
  const held = view !== null && tabs.edited.has(view.path);
  /** A tab of the same document reads it too once it is on disk. */
  const edit = useFileEdit(root ?? null, view, held, view !== null && isMarkdown(view) ? laidOut : null, () => {
    if (view !== null) tabs.reread(view.path);
  });
  const editable = edit.read.state === "open";
  const original = view !== null && !isPdf(view) && isOriginal(view.path) ? view.path : null;
  const { versions, failure: unread } = useVersions(root ?? null, original, edit.source?.sha256 ?? null);
  /** The version chosen last, by its name; the present one until one is. */
  const [chosen, setChosen] = useState<string | null>(null);
  const compared = look === "changes" && versions.length > 0 ? (versions.find(({ name }) => name === chosen) ?? versions[0]) : null;
  const looks = view !== null && isMarkdown(view) ? LOOKS : versions.length > 0 ? LOOKS.filter(([name]) => name === "source") : [];
  /** The source of a file that may be edited is what is shown. */
  const typing = editable && !laidOut && compared === null;
  /** The editor is made once its look is chosen and kept from then on, so a look at the document loses no undo. */
  const [typedIn, setTypedIn] = useState(false);
  if (typing && !typedIn) setTypedIn(true);
  const editor = useRef<EditorHandle>(null);
  const text = view === null ? "" : !editable ? fileText(view) : laidOut ? edit.readable : edit.text;
  const quote = useMemo(() => {
    if (view === null) return [];
    if (!editable) return marksOf(view);
    const mark = laidOut ? edit.readableQuote : edit.quote;
    return mark === null ? [] : [mark];
  }, [view, editable, laidOut, edit.quote, edit.readableQuote?.start, edit.readableQuote?.end]);
  const problems = useProblems(
    view === null || root === undefined || edit.read.state === "reading"
      ? null
      : { root, path: view.path, page: view.page, text, typed: editable, markdown: isMarkdown(view) },
  );
  /** The place or the card to bring into view once it is drawn. */
  const [target, setTarget] = useState<{ id: number; card: boolean } | null>(null);
  const hover = useHover((ids) => {
    problems.toggle(ids);
    setTarget({ id: ids[ids.length - 1], card: true });
  });
  const [listOpen, setListOpen] = useState(false);
  /** What goes on once the question of edits not saved is answered; null while it is not asked. */
  const [next, setNext] = useState<{ then: () => void } | null>(null);
  /** The app asks of edits not saved before it closes: over this window, whose own question gives way. */
  const { asked: closing, keep } = useContext(UnsavedContext);
  if (closing && next !== null) setNext(null);
  const asking = closing || (next !== null && view !== null);
  const { open } = problems;
  const leave: Leaving = (then) => (edit.unsaved() ? setNext({ then }) : then());
  const leaveNow = useRef(leave);
  leaveNow.current = leave;
  useImperativeHandle(leaving, () => (then) => leaveNow.current(then), []);
  /** The question hears Esc itself. */
  const escape = useRef(() => {});
  escape.current = asking ? () => {} : listOpen ? () => setListOpen(false) : open.size > 0 ? problems.foldAll : () => leave(onClose);

  /** Ctrl+S; the question of edits not saved is answered by its own buttons. */
  const saveNow = useRef<() => unknown>(() => {});
  saveNow.current = asking ? () => {} : () => edit.save();

  const saveLatest = useRef(edit.save);
  saveLatest.current = edit.save;
  const unsavedPath = edit.dirty && view !== null ? view.path : null;
  useEffect(() => {
    if (unsavedPath !== null) return keep({ path: unsavedPath, save: () => saveLatest.current() });
  }, [unsavedPath, keep]);

  function restore(version: OriginalVersion) {
    leave(async () => {
      if (await edit.restore(version.name)) setChosen(null);
    });
  }

  async function saveAndLeave(then: () => void) {
    const saved = await edit.save();
    setNext(null);
    if (saved) then();
  }

  const alignNow = useRef(() => {});
  const askingNow = useRef(asking);
  askingNow.current = asking;
  useEffect(() => {
    const returnTo = document.activeElement as HTMLElement | null;
    closeButton.current?.focus();
    const onKey = (event: KeyboardEvent) => {
      if (!askingNow.current) keepFocusInside(event, dialog.current);
      /* The editor's own search closes by the same key and says so. */
      if (event.key === "Escape" && !event.defaultPrevented) escape.current();
      if ((event.ctrlKey || event.metaKey) && !event.altKey && !event.shiftKey && (event.code === "KeyS" || event.key === "s")) {
        event.preventDefault();
        saveNow.current();
      }
      if (event.shiftKey && event.altKey && !event.ctrlKey && !event.metaKey && event.code === "KeyF") {
        event.preventDefault();
        alignNow.current();
      }
    };
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("keydown", onKey);
      returnTo?.focus?.();
    };
  }, []);

  /** The question gives the keyboard back to what had it, but not into the editor: it lives in a root of its own. */
  const asked = useRef(false);
  useEffect(() => {
    if (asked.current && !asking && typing) editor.current?.focus();
    asked.current = asking;
  }, [asking]);

  useEffect(() => {
    dialog.current?.querySelector("mark")?.scrollIntoView?.({ block: "center" });
  }, [opened, look]);

  useEffect(() => {
    if (target === null) return;
    if (!target.card && editor.current !== null && typing) editor.current.show(problems.places[target.id].spots[0].from);
    else if (!target.card) placeOf(dialog.current, target.id)?.scrollIntoView?.({ block: "center" });
    dialog.current?.querySelector(`[data-card="${target.id}"]`)?.scrollIntoView?.({ block: "nearest" });
  }, [target]);

  function go(id: number) {
    standAt(problems.go(id));
  }

  function goToPlace(place: number) {
    const { ids } = problems.places[place];
    const told = problems.current?.problem;
    standAt(problems.go(told !== undefined && ids.includes(told) ? told : ids[0], place));
  }

  function standAt(place: number | null) {
    hover.hide();
    setListOpen(false);
    setTarget(place === null ? null : { id: place, card: false });
  }

  const insert = typing && !edit.replacing
    ? (offset: number, symbol: string) => {
        hover.hide();
        editor.current?.insert(offset, symbol);
      }
    : undefined;
  const cards = (ids: number[]) =>
    [...new Set(ids)]
      .filter((id) => open.has(id))
      .map((id) => <PlaceCard key={`card${id}`} id={id} problems={problems} onFold={() => problems.toggle([id])} onInsert={insert} />);

  const title = opened.state === "shown" ? viewTitle(opened.view) : opened.title;
  const marks = useMemo(() => [...quote, ...problems.marks], [quote, problems.marks]);
  const plain = useMemo(() => edit.source !== null && tooLarge(edit.source.text), [edit.source]);
  const formatting = useAlign({ root: root ?? null, path: view?.path ?? "", text: edit.text, tooLarge: plain, editor });
  /** Shift+Alt+F, where the file is typed in. */
  alignNow.current = typing && !asking && !edit.replacing ? formatting.run : () => {};
  const readOnly = edit.read.state === "refused" ? edit.read.reason : null;

  /* Out of the panel it is opened from: a narrow window hides the panel, and the typed text would go with it. */
  return createPortal(
    <div className="modal-backdrop" onMouseDown={(event) => event.target === event.currentTarget && leave(onClose)}>
      <div
        ref={dialog}
        role="dialog"
        aria-modal="true"
        aria-label={title}
        className="modal modal--file"
        onMouseDown={(event) => !(event.target as Element).closest(".problems-list, .problems-open") && setListOpen(false)}
      >
        <header className="modal-head">
          <div className="modal-title">
            <p className="modal-path">{title}</p>
            {opened.state === "shown" && (
              <span className={`kind-badge kind-badge--${opened.view.kind}`}>{SOURCE_NAMES[opened.view.kind]}</span>
            )}
          </div>
          {problems.problems.length > 0 && compared === null && (
            <button type="button" className="button-quiet problems-open" aria-expanded={listOpen} onClick={() => setListOpen(!listOpen)}>
              Проблемы: {problems.problems.length} <span aria-hidden="true">{listOpen ? "▴" : "▾"}</span>
            </button>
          )}
          {looks.length > 0 && (
            <div role="radiogroup" aria-label="Вид файла" className={`segmented modal-looks${versions.length > 0 && looks.length > 1 ? " segmented--three" : ""}`}>
              {(versions.length > 0 ? [...looks, CHANGES] : looks).map(([name, label]) => (
                <button
                  key={name}
                  type="button"
                  role="radio"
                  aria-checked={name === (compared !== null ? "changes" : laidOut ? "laid-out" : "source")}
                  className="segmented-item"
                  onClick={() => setLook(name)}
                >
                  {label}
                </button>
              ))}
            </div>
          )}
          {editable && (
            <>
              <span role="status" aria-label="Правки" className="modal-edits">
                {edit.dirty ? (
                  <>
                    ●<span className="modal-edits-word"> не сохранено</span>
                  </>
                ) : edit.notice?.kind === "saved" ? (
                  "Сохранено"
                ) : edit.notice?.kind === "restored" ? (
                  "Версия возвращена"
                ) : null}
              </span>
              {typing && (
                <button
                  type="button"
                  className="button-quiet modal-align"
                  title={formatting.refusal ?? "Shift+Alt+F"}
                  aria-disabled={formatting.refusal !== null}
                  onClick={() => alignNow.current()}
                >
                  Оформить
                </button>
              )}
              <button type="button" className="button-primary modal-save" title="Ctrl+S" disabled={!edit.dirty || held || edit.saving} onClick={() => void edit.save()}>
                Сохранить
              </button>
            </>
          )}
          <button ref={closeButton} type="button" className="modal-close button-quiet" onClick={() => leave(onClose)}>
            Закрыть
          </button>
        </header>
        {listOpen && (
          <div className="problems-list-place">
            <ProblemsList problems={problems} onGo={go} />
          </div>
        )}
        {opened.state === "loading" && <p className="modal-note">Открываю…</p>}
        {opened.state === "failed" && (
          <p role="alert" className="error">
            {opened.message}
          </p>
        )}
        {opened.state === "shown" && (
          <ProblemsContext value={problems.shown}>
            {opened.cited !== null && opened.view.marked === null && (
              <div className="modal-missed">
                <p>{opened.view.kind === "report" ? MISSED_IN_REPORT : MISSED_IN_FILE} Блокнот цитировал:</p>
                <blockquote>{opened.cited}</blockquote>
              </div>
            )}
            <SaveTrouble
              notice={edit.notice}
              saving={edit.saving}
              onReadAgain={edit.readAgain}
              onSaveAnyway={(base) => void edit.save(base)}
            />
            {readOnly !== null && !laidOut && <p className="modal-hint">Только чтение: {readOnly}</p>}
            {unread !== null && <p className="modal-hint">Версии не прочитаны: {unread}</p>}
            {held && edit.dirty && <p className="modal-hint">Сохранить нельзя: {HELD_IN_TAB}</p>}
            {typing && (
              <p role="status" aria-label="Оформление" className="modal-hint">
                {formatting.told}
              </p>
            )}
            {typing && plain && (
              <p className="modal-hint">Файл слишком большой: правится без подсветки и проверки синтаксиса</p>
            )}
            <div className="modal-columns">
              <div className="modal-body">
                {edit.read.state === "open" && typedIn && (
                  <div ref={typing ? shownText : null} className="modal-text modal-text--source" hidden={!typing} onScroll={hover.hide}>
                    <CodeEditor
                      key={edit.read.reads}
                      ref={editor}
                      path={opened.view.path}
                      text={edit.text}
                      saved={edit.read.source.text}
                      marks={typing ? marks : NO_MARKS}
                      cards={cards}
                      plain={plain}
                      locked={edit.replacing}
                      pointer={hover.text}
                      onChange={(typed, shift, before) => {
                        hover.hide();
                        edit.type(typed, shift);
                        problems.move(before, typed, shift);
                      }}
                    />
                  </div>
                )}
                {compared !== null && edit.source !== null && root !== undefined ? (
                  <div className="modal-text modal-text--changes">
                    <VersionChanges root={root} path={opened.view.path} version={compared} sha256={edit.source.sha256} />
                  </div>
                ) : laidOut ? (
                  <div ref={shownText} className="modal-text modal-text--laid-out" {...hover.text}>
                    <MarkdownView text={text} marks={marks} cards={cards} />
                  </div>
                ) : editable ? null : !isPdf(opened.view) ? (
                  <div ref={shownText} className="modal-text modal-text--source" {...hover.text}>
                    <SourceView text={text} path={opened.view.path} marks={marks} cards={cards} />
                  </div>
                ) : (
                  <pre ref={shownText as RefObject<HTMLPreElement | null>} className={`modal-text modal-text--${opened.view.kind}`} {...hover.text}>
                    <PlainView text={text} marks={marks} cards={cards} />
                  </pre>
                )}
                {compared === null && (
                  <ProblemTicks
                    problems={problems}
                    text={shownText}
                    topOf={typing ? (place) => editor.current?.topOf(problems.places[place].spots[0].from) ?? 0 : undefined}
                    onGo={goToPlace}
                  />
                )}
              </div>
              {versions.length > 0 && (
                <VersionsList
                  versions={versions}
                  chosen={compared}
                  busy={edit.saving || held}
                  onChoose={(version) => {
                    setChosen(version.name);
                    setLook("changes");
                  }}
                  onRestore={restore}
                />
              )}
            </div>
            <FloatingCards hover={hover} problems={problems} onInsert={insert} />
            {root !== undefined && compared === null && <ProblemsLine problems={problems} editing={editable} onGo={go} />}
          </ProblemsContext>
        )}
      </div>
      {next !== null && view !== null && (
        <ConfirmDialog
          title="Сохранить правки?"
          message={`В ${view.path.slice(view.path.lastIndexOf("/") + 1)} есть несохранённые правки.`}
          confirmLabel="Не сохранять"
          cancelLabel="Вернуться"
          safe={{ label: "Сохранить", onChoose: () => void saveAndLeave(next.then) }}
          busy={edit.saving}
          onConfirm={() => {
            setNext(null);
            next.then();
          }}
          onCancel={() => setNext(null)}
        />
      )}
    </div>,
    document.body,
  );
}
