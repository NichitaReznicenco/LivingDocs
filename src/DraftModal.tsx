import { useEffect, useRef } from "react";

import { DocumentDraft } from "./api";
import { DiffView } from "./diffView";

/** The draft over the window: `writing` while it goes to the project, `failure` when it did not. */
export type ShownDraft = { draft: DocumentDraft; writing: boolean; failure: string | null };

/**
 * A document the notebook wrote, shown with its warnings before anything changes in the project as its diff against the
 * file: a new one all added.
 * «Записать» writes it; «Доработать» goes back to the discussion and «Отказаться» drops it, both without writing; Esc
 * and the backdrop drop it too. Focus goes back where it was.
 */
export function DraftModal({
  shown,
  onWrite,
  onRework,
  onDiscard,
}: {
  shown: ShownDraft;
  onWrite: () => void;
  onRework: () => void;
  onDiscard: () => void;
}) {
  const writeButton = useRef<HTMLButtonElement>(null);
  const onDiscardRef = useRef(onDiscard);
  onDiscardRef.current = onDiscard;
  const { draft, writing, failure } = shown;
  const isNew = draft.base_hash === null;

  useEffect(() => {
    const returnTo = document.activeElement as HTMLElement | null;
    writeButton.current?.focus();
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") onDiscardRef.current();
    };
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("keydown", onKey);
      returnTo?.focus?.();
    };
  }, []);

  return (
    <div className="modal-backdrop" onMouseDown={(event) => event.target === event.currentTarget && onDiscard()}>
      <div role="dialog" aria-modal="true" aria-label={`Черновик: ${draft.path}`} className="modal">
        <header className="modal-head">
          <div>
            <p className="modal-path">{draft.path}</p>
            <span className="draft-badge">{isNew ? "новый документ" : "обновление документа"}</span>
          </div>
        </header>
        {draft.warnings.map((warning) => (
          <p key={warning} className="hint draft-warning">
            {warning}
          </p>
        ))}
        {failure !== null && (
          <p role="alert" className="error">
            {failure}
          </p>
        )}
        <div className="modal-text draft-diff">
          <DiffView blocks={draft.diff} path={draft.path} />
        </div>
        <div className="draft-actions">
          <button ref={writeButton} type="button" disabled={writing} onClick={onWrite}>
            {writing ? "Записываю…" : "Записать"}
          </button>
          <button type="button" disabled={writing} onClick={onRework}>
            Доработать
          </button>
          <button type="button" disabled={writing} onClick={onDiscard}>
            Отказаться
          </button>
        </div>
      </div>
    </div>
  );
}
