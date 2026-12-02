import { useEffect, useRef } from "react";

import { DocumentView } from "./api";
import { SOURCE_NAMES } from "./kinds";

/** What the dialog shows: the file once it is read, or why it could not be. `cited` is the citation it was opened from. */
export type Opened =
  | { state: "loading"; title: string; cited: string | null }
  | { state: "shown"; view: DocumentView; cited: string | null }
  | { state: "failed"; title: string; message: string };

const MISSED_IN_FILE = "Файл изменился после синхронизации — фрагмент не найден.";
/** The report is quoted from the discussion materials, not from a sync. */
const MISSED_IN_REPORT = "Цитата не найдена в отчёте.";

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
  const mark = useRef<HTMLElement>(null);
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
    mark.current?.scrollIntoView?.({ block: "center" });
  }, [opened]);

  const title = opened.state === "shown" ? viewTitle(opened.view) : opened.title;

  return (
    <div className="modal-backdrop" onMouseDown={(event) => event.target === event.currentTarget && onClose()}>
      <div role="dialog" aria-modal="true" aria-label={title} className="modal">
        <header className="modal-head">
          <div>
            <p className="modal-path">{title}</p>
            {opened.state === "shown" && (
              <span className={`kind-badge kind-badge--${opened.view.kind}`}>{SOURCE_NAMES[opened.view.kind]}</span>
            )}
          </div>
          <button ref={closeButton} type="button" className="modal-close" onClick={onClose}>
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
            <pre className={`modal-text modal-text--${opened.view.kind}`}>
              {opened.view.before}
              {opened.view.marked !== null && <mark ref={mark}>{opened.view.marked}</mark>}
              {opened.view.after}
            </pre>
          </>
        )}
      </div>
    </div>
  );
}
