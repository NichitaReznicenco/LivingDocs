import { useEffect, useRef, useState } from "react";

import { DocumentView } from "./api";
import { SOURCE_NAMES } from "./kinds";
import { MarkdownView } from "./markdown";
import { Mark, ProblemsContext } from "./marks";
import { FloatingCards, placeOf, ProblemCard, ProblemsPanel, useHover, useProblems } from "./problems";
import { PlainView, SourceView } from "./sourceView";

/**
 * What the dialog shows: the file once it is read, or why it could not be. `cited` is the citation it was opened from,
 * `root` the project a file is of: its problems are looked for there; without it the text is no file of a project.
 */
export type Opened =
  | { state: "loading"; title: string; cited: string | null }
  | { state: "shown"; view: DocumentView; cited: string | null; root?: string }
  | { state: "failed"; title: string; message: string };

const MISSED_IN_FILE = "Файл изменился после синхронизации — фрагмент не найден.";
/** The report is quoted from the discussion materials, not from a sync. */
const MISSED_IN_REPORT = "Цитата не найдена в отчёте.";

/** How a Markdown file is shown: laid out as a document, or as its source. */
type Look = "laid-out" | "source";
const LOOKS: [Look, string][] = [
  ["laid-out", "Оформлено"],
  ["source", "Исходник"],
];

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

/**
 * A project file over the window, the cited fragment marked and scrolled into view.
 * Esc, the close button and a click on the backdrop close it; focus goes back where it was.
 */
export function DocumentModal({ opened, onClose }: { opened: Opened; onClose: () => void }) {
  const closeButton = useRef<HTMLButtonElement>(null);
  const dialog = useRef<HTMLDivElement>(null);
  const [look, setLook] = useState<Look>("laid-out");
  const view = opened.state === "shown" ? opened.view : null;
  const root = opened.state === "shown" ? opened.root : undefined;
  const text = view === null ? "" : fileText(view);
  const problems = useProblems(
    view === null || root === undefined
      ? null
      : { root, path: view.path, page: view.page, text, markdown: isMarkdown(view) },
  );
  /** The place or the card to bring into view once it is drawn. */
  const [target, setTarget] = useState<{ id: number; card: boolean } | null>(null);
  const hover = useHover((ids) => {
    problems.toggle(ids);
    setTarget({ id: ids[ids.length - 1], card: true });
  });
  const { open, setOpen } = problems;
  const closing = useRef(onClose);
  closing.current = open.size > 0 ? () => setOpen(new Set()) : onClose;

  useEffect(() => {
    const returnTo = document.activeElement as HTMLElement | null;
    closeButton.current?.focus();
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") closing.current();
    };
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("keydown", onKey);
      returnTo?.focus?.();
    };
  }, []);

  useEffect(() => {
    dialog.current?.querySelector("mark")?.scrollIntoView?.({ block: "center" });
  }, [opened, look]);

  useEffect(() => {
    if (target === null) return;
    const place = placeOf(dialog.current, target.id);
    if (target.card) dialog.current?.querySelector(`[data-card="${target.id}"]`)?.scrollIntoView?.({ block: "nearest" });
    else place?.scrollIntoView?.({ block: "center" });
  }, [target]);

  function go(id: number) {
    hover.hide();
    setOpen(new Set([id]));
    setTarget({ id, card: false });
  }

  /** Leads to the next listed problem that has a place, or the previous one, from the one open now. */
  function step(by: 1 | -1) {
    const placed = problems.listed.filter((id) => problems.problems[id].spot !== null);
    if (placed.length === 0) return;
    const at = placed.findIndex((id) => open.has(id));
    go(placed[at < 0 ? (by > 0 ? 0 : placed.length - 1) : (at + by + placed.length) % placed.length]);
  }

  const cards = (ids: number[]) =>
    ids
      .filter((id) => open.has(id))
      .map((id) => (
        <ProblemCard key={`card${id}`} id={id} problem={problems.problems[id]} onFold={() => problems.toggle([id])} />
      ));

  const title = opened.state === "shown" ? viewTitle(opened.view) : opened.title;
  const marks = view === null ? [] : [...marksOf(view), ...problems.marks];
  const hasPlaces = problems.marks.length > 0;

  return (
    <div className="modal-backdrop" onMouseDown={(event) => event.target === event.currentTarget && onClose()}>
      <div ref={dialog} role="dialog" aria-modal="true" aria-label={title} className="modal modal--file">
        <header className="modal-head">
          <div className="modal-title">
            <p className="modal-path">{title}</p>
            {opened.state === "shown" && (
              <span className={`kind-badge kind-badge--${opened.view.kind}`}>{SOURCE_NAMES[opened.view.kind]}</span>
            )}
          </div>
          {hasPlaces && (
            <div className="problem-steps">
              <button type="button" className="button-quiet" aria-label="Предыдущая проблема" onClick={() => step(-1)}>
                ↑
              </button>
              <button type="button" className="button-quiet" aria-label="Следующая проблема" onClick={() => step(1)}>
                ↓
              </button>
            </div>
          )}
          {opened.state === "shown" && isMarkdown(opened.view) && (
            <div role="radiogroup" aria-label="Вид файла" className="segmented modal-looks">
              {LOOKS.map(([name, label]) => (
                <button
                  key={name}
                  type="button"
                  role="radio"
                  aria-checked={look === name}
                  className="segmented-item"
                  onClick={() => setLook(name)}
                >
                  {label}
                </button>
              ))}
            </div>
          )}
          <button ref={closeButton} type="button" className="modal-close button-quiet" onClick={onClose}>
            Закрыть
          </button>
        </header>
        {opened.state === "loading" && <p className="modal-note">Открываю…</p>}
        {opened.state === "failed" && (
          <p role="alert" className="error">
            {opened.message}
          </p>
        )}
        {opened.state === "shown" && (
          <ProblemsContext value={problems}>
            {opened.cited !== null && opened.view.marked === null && (
              <div className="modal-missed">
                <p>{opened.view.kind === "report" ? MISSED_IN_REPORT : MISSED_IN_FILE} Блокнот цитировал:</p>
                <blockquote>{opened.cited}</blockquote>
              </div>
            )}
            {isMarkdown(opened.view) && look === "laid-out" ? (
              <div className="modal-text modal-text--laid-out" {...hover.text}>
                <MarkdownView text={text} marks={marks} cards={cards} />
              </div>
            ) : !isPdf(opened.view) ? (
              <div className="modal-text modal-text--source" {...hover.text}>
                <SourceView text={text} path={opened.view.path} marks={marks} cards={cards} />
              </div>
            ) : (
              <pre className={`modal-text modal-text--${opened.view.kind}`} {...hover.text}>
                <PlainView text={text} marks={marks} cards={cards} />
              </pre>
            )}
            <FloatingCards hover={hover} problems={problems} />
            {root !== undefined && <ProblemsPanel problems={problems} onGo={go} />}
          </ProblemsContext>
        )}
      </div>
    </div>
  );
}
