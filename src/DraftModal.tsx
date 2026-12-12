import { useEffect, useRef } from "react";

import { DiffBlock, DocumentDraft } from "./api";

/** The draft over the window: `writing` while it goes to the project, `failure` when it did not. */
export type ShownDraft = { draft: DocumentDraft; writing: boolean; failure: string | null };

/** "1 строка", "3 строки", "5 строк". */
export function lineCount(count: number): string {
  const tens = count % 100;
  const ones = count % 10;
  if (tens >= 11 && tens <= 14) return `${count} строк`;
  if (ones === 1) return `${count} строка`;
  if (ones >= 2 && ones <= 4) return `${count} строки`;
  return `${count} строк`;
}

const CHANGED_LABELS = { removed: "было", added: "стало" } as const;

/** The file as it was to the draft or edit: what stays is folded, what goes and what comes is shown. */
export function DiffView({ blocks }: { blocks: DiffBlock[] }) {
  return (
    <div className="modal-text draft-diff">
      {blocks.map((block, index) =>
        block.kind === "unchanged" ? (
          <details key={index} className="diff-block diff-unchanged">
            <summary>без изменений · {lineCount(block.lines.length)}</summary>
            <pre>{block.lines.join("\n")}</pre>
          </details>
        ) : (
          <section key={index} aria-label={CHANGED_LABELS[block.kind]} className={`diff-block diff-${block.kind}`}>
            <p className="diff-label">{CHANGED_LABELS[block.kind]}</p>
            <pre>{block.lines.join("\n")}</pre>
          </section>
        ),
      )}
    </div>
  );
}

/**
 * A document the notebook wrote, shown with its warnings before anything changes in the project: a new one whole, one
 * already there as its diff.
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
        {isNew ? <pre className="modal-text">{draft.text}</pre> : <DiffView blocks={draft.diff} />}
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
