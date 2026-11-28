import { useEffect, useRef } from "react";

import { Edit, EditProposal } from "./api";
import { DiffView } from "./DraftModal";
import { LAYER_NAMES } from "./kinds";

const STATE_LABELS = { stale: "Устарела", refused: "Отброшена" } as const;

/** One edit: its file and layer, its diff, why it was proposed and on which remark; a stale or refused one says why. */
function EditView({ edit }: { edit: Edit }) {
  return (
    <li className={`edit edit-${edit.state}`}>
      <p className="edit-head">
        <span className="edit-number">{edit.number}.</span> <span className="modal-path">{edit.path}</span>
        {edit.layer !== null && <span className="draft-badge">{LAYER_NAMES[edit.layer]}</span>}
      </p>
      {edit.state !== "fit" && (
        <p className="hint edit-problem">
          {STATE_LABELS[edit.state]}: {edit.reason}
        </p>
      )}
      <DiffView blocks={edit.diff} />
      <p className="edit-rationale">
        {edit.rationale} · реплика {edit.remark}
      </p>
    </li>
  );
}

/**
 * The edit model's edits over the window, with the warnings above them. Nothing is written from here yet: «Закрыть»,
 * Esc and the backdrop close the list, and focus goes back where it was.
 */
export function EditsModal({ proposal, onClose }: { proposal: EditProposal; onClose: () => void }) {
  const closeButton = useRef<HTMLButtonElement>(null);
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

  return (
    <div className="modal-backdrop" onMouseDown={(event) => event.target === event.currentTarget && onClose()}>
      <div role="dialog" aria-modal="true" aria-label="Предложенные правки" className="modal">
        <header className="modal-head">
          <p className="modal-path">Предложенные правки</p>
        </header>
        {proposal.warnings.map((warning) => (
          <p key={warning} className="hint draft-warning">
            {warning}
          </p>
        ))}
        {proposal.edits.length === 0 ? (
          <p className="chat-empty">В обсуждении нет договорённостей о правках.</p>
        ) : (
          <ol className="edits">
            {proposal.edits.map((edit) => (
              <EditView key={edit.number} edit={edit} />
            ))}
          </ol>
        )}
        <div className="draft-actions">
          <button ref={closeButton} type="button" onClick={onClose}>
            Закрыть
          </button>
        </div>
      </div>
    </div>
  );
}
