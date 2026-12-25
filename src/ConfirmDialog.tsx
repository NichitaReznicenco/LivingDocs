import { useEffect, useId, useRef } from "react";

import { keepFocusInside } from "./focus";

/**
 * «Вы точно уверены?» (or another `title`) over the window before something that cannot be undone; `note` is a second
 * line under the message, `safe` a way to go on that loses nothing, offered beside the one that does. Focus starts on
 * «Отмена» and stays inside; Escape and a click on the backdrop cancel; focus goes back where it was. A window under it
 * hears neither Escape nor Tab meanwhile, or it would close or take the focus.
 */
export function ConfirmDialog({
  title = "Вы точно уверены?",
  message,
  note,
  confirmLabel,
  cancelLabel = "Отмена",
  safe,
  busy = false,
  onConfirm,
  onCancel,
}: {
  title?: string;
  message: string;
  note?: string;
  confirmLabel: string;
  cancelLabel?: string;
  safe?: { label: string; onChoose: () => void };
  busy?: boolean;
  onConfirm: () => void;
  onCancel: () => void;
}) {
  const titleId = useId();
  const messageId = useId();
  const noteId = useId();
  const box = useRef<HTMLDivElement>(null);
  const cancelButton = useRef<HTMLButtonElement>(null);
  const onCancelRef = useRef(onCancel);
  onCancelRef.current = onCancel;

  useEffect(() => {
    const returnTo = document.activeElement as HTMLElement | null;
    cancelButton.current?.focus();
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Escape" && event.key !== "Tab") return;
      event.stopPropagation();
      if (event.key === "Escape") onCancelRef.current();
      keepFocusInside(event, box.current);
    };
    document.addEventListener("keydown", onKey, true);
    return () => {
      document.removeEventListener("keydown", onKey, true);
      returnTo?.focus?.();
    };
  }, []);

  return (
    <div className="modal-backdrop" onMouseDown={(event) => event.target === event.currentTarget && onCancel()}>
      <div
        ref={box}
        role="alertdialog"
        aria-modal="true"
        aria-labelledby={titleId}
        aria-describedby={note === undefined ? messageId : `${messageId} ${noteId}`}
        className="modal confirm"
      >
        <h2 id={titleId} className="confirm-title">
          {title}
        </h2>
        <p id={messageId} className="confirm-message">
          {message}
        </p>
        {note !== undefined && (
          <p id={noteId} className="confirm-message">
            {note}
          </p>
        )}
        <div className="confirm-actions">
          <button ref={cancelButton} type="button" className="button-quiet" onClick={onCancel}>
            {cancelLabel}
          </button>
          <button type="button" className="button-danger" disabled={busy} onClick={onConfirm}>
            {confirmLabel}
          </button>
          {safe !== undefined && (
            <button type="button" className="button-primary" disabled={busy} onClick={safe.onChoose}>
              {safe.label}
            </button>
          )}
        </div>
      </div>
    </div>
  );
}
