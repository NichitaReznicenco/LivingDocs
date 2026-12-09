import { useEffect, useId, useRef } from "react";

/**
 * Asks once whether a project's files may go to a service. Both answers are recorded by the caller, so the prompt has
 * no way out but them: Escape and the backdrop do nothing. Focus starts on the allowing button.
 */
export function ConsentPrompt({
  title,
  text,
  allowLabel,
  denyLabel,
  busy = false,
  error = null,
  onAllow,
  onDeny,
}: {
  title: string;
  text: string;
  allowLabel: string;
  denyLabel: string;
  busy?: boolean;
  error?: string | null;
  onAllow: () => void;
  onDeny: () => void;
}) {
  const titleId = useId();
  const textId = useId();
  const allowButton = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    const returnTo = document.activeElement as HTMLElement | null;
    allowButton.current?.focus();
    return () => returnTo?.focus?.();
  }, []);

  return (
    <div className="modal-backdrop">
      <div role="dialog" aria-modal="true" aria-labelledby={titleId} aria-describedby={textId} className="modal consent-prompt">
        <h2 id={titleId} className="confirm-title">
          {title}
        </h2>
        <p id={textId} className="confirm-message">
          {text}
        </p>
        {error && (
          <p role="alert" className="error">
            {error}
          </p>
        )}
        <div className="confirm-actions">
          <button ref={allowButton} type="button" className="button-primary" disabled={busy} onClick={onAllow}>
            {allowLabel}
          </button>
          <button type="button" className="button-quiet" disabled={busy} onClick={onDeny}>
            {denyLabel}
          </button>
        </div>
      </div>
    </div>
  );
}
