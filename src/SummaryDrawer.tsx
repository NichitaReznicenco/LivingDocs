import { useEffect, useMemo, useRef, useState } from "react";

import { errorMessage, openCreated } from "./api";
import type { Attachment } from "./api";
import { ActionIcon } from "./ActionTile";
import { MarkdownView } from "./markdown";
import { Told } from "./mismatch";
import { SummaryParts, summaryParts } from "./summarySteps";

/** What a fresh read of the feed says of a summary whose file could not be read: still listed, or gone. */
export type SummaryVerdict = "listed" | "missing";

type Shown = { state: "loading" } | { state: "shown"; text: string } | { state: "failed"; message: string };

const TITLE = "Сводка";
const NEXT_TITLE = "Что дальше";
const MISSING = "Файл сводки не найден";

/** All of «Что дальше» first, its steps numbered in order, the other sections folded under it. */
function Parts({ parts, onDiscuss }: { parts: SummaryParts; onDiscuss: (step: Attachment) => void }) {
  return (
    <>
      {parts.intro !== "" && (
        <div className="summary-next-text">
          <MarkdownView text={parts.intro} />
        </div>
      )}
      <ol aria-label={NEXT_TITLE} className="summary-steps">
        {parts.steps.map(({ title, why, under }, index) => (
          <li key={index} className="summary-step">
            {under !== undefined && (
              <div className="summary-next-text summary-step-under">
                <MarkdownView text={under} />
              </div>
            )}
            <span aria-hidden="true" className="summary-step-number">
              {index + 1}
            </span>
            <div className="summary-step-text">
              {title !== null && (
                <p className="summary-step-title">
                  <Told text={title} />
                </p>
              )}
              {why !== "" && <MarkdownView text={why} />}
              <button
                type="button"
                className="button-quiet"
                aria-label={`Обсудить: ${title ?? NEXT_TITLE}`}
                onClick={() => onDiscuss({ kind: "step", title, text: why })}
              >
                Обсудить
              </button>
            </div>
          </li>
        ))}
      </ol>
      {parts.rest !== "" && (
        <div className="summary-next-text">
          <MarkdownView text={parts.rest} />
        </div>
      )}
      {parts.sections.map(({ heading, text, count }) => (
        <details key={heading} className="summary-section">
          <summary>
            <b>{heading}</b>
            {count !== null && <span className="summary-section-count">{count}</span>}
          </summary>
          <MarkdownView text={text} />
        </details>
      ))}
    </>
  );
}

/**
 * A summary's file in a panel over the feed, beside the open chat, which it leaves as it is: all it says under «Что
 * дальше», then the other sections folded; a text without that section as it is. `when` is the summary's
 * moment as the feed words it. Esc and «×» close it, unless a
 * modal dialog stands over it; focus goes back where it was. A file that cannot be read is told by `onFailed`, and the
 * panel waits for `verdict`, the feed read again, to tell a deleted file from another refusal.
 */
export function SummaryDrawer({
  root,
  path,
  when,
  onClose,
  onDiscuss,
  onShowFile,
  onFailed,
  verdict,
}: {
  root: string;
  path: string;
  when: string;
  onClose: () => void;
  onDiscuss: (step: Attachment) => void;
  onShowFile: () => void;
  onFailed: () => void;
  verdict?: SummaryVerdict;
}) {
  const [shown, setShown] = useState<Shown>({ state: "loading" });
  const closeButton = useRef<HTMLButtonElement>(null);
  const onCloseRef = useRef(onClose);
  onCloseRef.current = onClose;
  const onFailedRef = useRef(onFailed);
  onFailedRef.current = onFailed;

  useEffect(() => {
    const returnTo = document.activeElement as HTMLElement | null;
    closeButton.current?.focus();
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape" && !document.querySelector('[aria-modal="true"]')) onCloseRef.current();
    };
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("keydown", onKey);
      returnTo?.focus?.();
    };
  }, []);

  useEffect(() => {
    let cancelled = false;
    setShown({ state: "loading" });
    openCreated(root, "summary", path)
      .then((view) => {
        if (!cancelled) setShown({ state: "shown", text: view.before + (view.marked ?? "") + view.after });
      })
      .catch((failure) => {
        if (cancelled) return;
        setShown({ state: "failed", message: errorMessage(failure) });
        onFailedRef.current();
      });
    return () => {
      cancelled = true;
    };
  }, [root, path]);

  const text = shown.state === "shown" ? shown.text : null;
  const parts = useMemo(() => (text === null ? null : summaryParts(text)), [text]);

  return (
    <div role="dialog" aria-label={TITLE} className="summary-drawer">
      <header className="summary-drawer-head">
        <span className="feed-icon feed-icon--summary">
          <ActionIcon kind="sum" />
        </span>
        <div className="summary-drawer-titles">
          <p className="summary-drawer-title">
            {parts === null ? (
              `${TITLE} · ${when}`
            ) : (
              <>
                {NEXT_TITLE} <span className="summary-drawer-when">сводка, {when}</span>
              </>
            )}
          </p>
          <p className="summary-drawer-path" title={path}>
            {path}
          </p>
        </div>
        <button ref={closeButton} type="button" className="icon-button summary-drawer-close" aria-label="Закрыть" title="Закрыть" onClick={onClose}>
          ×
        </button>
      </header>
      <div className="summary-drawer-body">
        {(shown.state === "loading" || (shown.state === "failed" && verdict === undefined)) && (
          <p className="modal-note">Открываю…</p>
        )}
        {shown.state === "failed" && verdict !== undefined && (
          <p role="alert" className="error">
            {verdict === "missing" ? MISSING : shown.message}
          </p>
        )}
        {text !== null && (parts === null ? <MarkdownView text={text} /> : <Parts parts={parts} onDiscuss={onDiscuss} />)}
      </div>
      <footer className="summary-drawer-foot">
        <button type="button" className="button-quiet" onClick={onShowFile}>
          Показать в дереве
        </button>
      </footer>
    </div>
  );
}
