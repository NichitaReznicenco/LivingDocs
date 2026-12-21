import { useEffect, useRef, useState } from "react";

import { DocumentView } from "./api";
import { SOURCE_NAMES } from "./kinds";
import { Mark, MarkdownView } from "./markdown";
import { SourceView } from "./sourceView";

/** What the dialog shows: the file once it is read, or why it could not be. `cited` is the citation it was opened from. */
export type Opened =
  | { state: "loading"; title: string; cited: string | null }
  | { state: "shown"; view: DocumentView; cited: string | null }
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
  const onCloseRef = useRef(onClose);
  onCloseRef.current = onClose;

  useEffect(() => {
    const returnTo = document.activeElement as HTMLElement | null;
    closeButton.current?.focus();
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") onCloseRef.current();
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

  const title = opened.state === "shown" ? viewTitle(opened.view) : opened.title;

  return (
    <div className="modal-backdrop" onMouseDown={(event) => event.target === event.currentTarget && onClose()}>
      <div ref={dialog} role="dialog" aria-modal="true" aria-label={title} className="modal">
        <header className="modal-head">
          <div className="modal-title">
            <p className="modal-path">{title}</p>
            {opened.state === "shown" && (
              <span className={`kind-badge kind-badge--${opened.view.kind}`}>{SOURCE_NAMES[opened.view.kind]}</span>
            )}
          </div>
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
          <>
            {opened.cited !== null && opened.view.marked === null && (
              <div className="modal-missed">
                <p>{opened.view.kind === "report" ? MISSED_IN_REPORT : MISSED_IN_FILE} Блокнот цитировал:</p>
                <blockquote>{opened.cited}</blockquote>
              </div>
            )}
            {isMarkdown(opened.view) && look === "laid-out" ? (
              <div className="modal-text modal-text--laid-out">
                <MarkdownView text={fileText(opened.view)} marks={marksOf(opened.view)} />
              </div>
            ) : !isPdf(opened.view) ? (
              <div className="modal-text modal-text--source">
                <SourceView text={fileText(opened.view)} path={opened.view.path} marks={marksOf(opened.view)} />
              </div>
            ) : (
              <pre className={`modal-text modal-text--${opened.view.kind}`}>
                {opened.view.before}
                {opened.view.marked !== null && <mark>{opened.view.marked}</mark>}
                {opened.view.after}
              </pre>
            )}
          </>
        )}
      </div>
    </div>
  );
}
