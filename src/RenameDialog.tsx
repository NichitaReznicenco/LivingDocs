import { FormEvent, useEffect, useId, useRef, useState } from "react";

const UNSAVED_NOTE = "Сохраните правку документа, прежде чем переименовать";

/** The folder part of a path with its last separator, the name and the extension, as the path writes them. */
function partsOf(path: string): { folder: string; stem: string; extension: string } {
  const cut = Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\")) + 1;
  const name = path.slice(cut);
  const dot = name.lastIndexOf(".");
  return dot <= 0
    ? { folder: path.slice(0, cut), stem: name, extension: "" }
    : { folder: path.slice(0, cut), stem: name.slice(0, dot), extension: name.slice(dot) };
}

/**
 * «Переименовать <kind>» over the window: the name without its extension, which is added back, the file it will rename
 * as typed, and room for why a name was refused. Enter renames, Escape and a click on the backdrop cancel; the focus
 * starts in the field and goes back where it was. `unsaved`: the file holds an edit not saved yet, so it is not renamed.
 */
export function RenameDialog({
  kindName,
  path,
  unsaved = false,
  busy = false,
  failure,
  onRename,
  onEdit,
  onCancel,
}: {
  /** The kind as the title names it: «подкаст», «сводку». */
  kindName: string;
  path: string;
  unsaved?: boolean;
  busy?: boolean;
  failure: string | null;
  onRename: (name: string) => void;
  /** The name changed: a refusal of the earlier one no longer stands. */
  onEdit?: () => void;
  onCancel: () => void;
}) {
  const parts = partsOf(path);
  const [name, setName] = useState(parts.stem);
  const titleId = useId();
  const fieldId = useId();
  const failureId = useId();
  const field = useRef<HTMLInputElement>(null);
  const onCancelRef = useRef(onCancel);
  onCancelRef.current = onCancel;

  useEffect(() => {
    const returnTo = document.activeElement as HTMLElement | null;
    field.current?.focus();
    field.current?.select();
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") onCancelRef.current();
    };
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("keydown", onKey);
      returnTo?.focus?.();
    };
  }, []);

  function submit(event: FormEvent) {
    event.preventDefault();
    if (!unsaved && !busy) onRename(name);
  }

  const reason = unsaved ? UNSAVED_NOTE : failure;
  return (
    <div className="modal-backdrop" onMouseDown={(event) => event.target === event.currentTarget && onCancel()}>
      <form role="dialog" aria-modal="true" aria-labelledby={titleId} className="modal confirm rename" onSubmit={submit}>
        <h2 id={titleId} className="confirm-title">
          {`Переименовать ${kindName}`}
        </h2>
        <label htmlFor={fieldId} className="rename-label">
          Название
        </label>
        <input
          ref={field}
          id={fieldId}
          className="rename-field"
          value={name}
          spellCheck={false}
          aria-invalid={failure !== null || undefined}
          aria-describedby={reason === null ? undefined : failureId}
          onChange={(event) => {
            setName(event.target.value);
            onEdit?.();
          }}
        />
        <p className="rename-target" title={`${parts.folder}${name}${parts.extension}`}>
          {`Файл переименуется: ${parts.folder}${name}${parts.extension}`}
        </p>
        {reason !== null && (
          <p id={failureId} role="alert" className="rename-failure">
            {reason}
          </p>
        )}
        <div className="confirm-actions">
          <button type="button" className="button-quiet" onClick={onCancel}>
            Отмена
          </button>
          <button type="submit" className="button-primary" disabled={busy || unsaved}>
            Переименовать
          </button>
        </div>
      </form>
    </div>
  );
}
