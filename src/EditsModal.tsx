import { useEffect, useRef, useState } from "react";

import { Edit, EditOutcome, EditProposal, EditsWritten, errorMessage } from "./api";
import { DiffView } from "./DraftModal";
import { LAYER_NAMES } from "./kinds";

const STATE_LABELS = { stale: "Устарела", refused: "Отброшена" } as const;
const OUTCOME_LABELS = { written: "Записана", rejected: "Отклонена", undecided: "Без решения" } as const;

type Choice = "accepted" | "rejected" | "undecided";
const CHOICES: ReadonlyArray<readonly [Choice, string]> = [
  ["accepted", "Принять"],
  ["rejected", "Отклонить"],
  ["undecided", "Не решено"],
];

function OutcomeView({ outcome }: { outcome: EditOutcome }) {
  if (outcome.outcome === "dropped") return <p className="hint edit-problem">Отпала: {outcome.reason}</p>;
  return <p className={`edit-outcome edit-outcome-${outcome.outcome}`}>{OUTCOME_LABELS[outcome.outcome]}</p>;
}

/** «Пересекается с правкой 1» or «Пересекается с правками 1, 3». */
function overlapNote(numbers: number[]): string {
  return `Пересекается с ${numbers.length === 1 ? "правкой" : "правками"} ${numbers.join(", ")}`;
}

/**
 * One edit: its file and layer, its diff, why it was proposed and on which remark. Before the write a fit one offers
 * the choice, dimmed while an edit it overlaps is accepted, and a stale or refused one says why; after it, each says
 * what became of it.
 */
function EditView({
  edit,
  choice,
  onChoose,
  locked,
  blockedBy,
  outcome,
}: {
  edit: Edit;
  choice: Choice;
  onChoose: (choice: Choice) => void;
  locked: boolean;
  blockedBy: number[];
  outcome: EditOutcome | undefined;
}) {
  const blocked = outcome === undefined && blockedBy.length > 0;
  return (
    <li className={`edit edit-${edit.state}${blocked ? " edit-blocked" : ""}`}>
      <p className="edit-head">
        <span className="edit-number">{edit.number}.</span> <span className="modal-path">{edit.path}</span>
        {edit.layer !== null && <span className="draft-badge">{LAYER_NAMES[edit.layer]}</span>}
      </p>
      {outcome !== undefined && <OutcomeView outcome={outcome} />}
      {outcome === undefined && edit.state !== "fit" && (
        <p className="hint edit-problem">
          {STATE_LABELS[edit.state]}: {edit.reason}
        </p>
      )}
      {blocked && <p className="hint edit-problem">{overlapNote(blockedBy)}</p>}
      <DiffView blocks={edit.diff} />
      <p className="edit-rationale">
        {edit.rationale} · реплика {edit.remark}
      </p>
      {outcome === undefined && edit.state === "fit" && (
        <div role="radiogroup" aria-label={`Решение по правке ${edit.number}`} className="edit-choice">
          {CHOICES.map(([value, label]) => (
            <label key={value}>
              <input
                type="radio"
                name={`edit-${edit.number}`}
                value={value}
                checked={choice === value}
                disabled={locked || blocked}
                onChange={() => onChoose(value)}
              />{" "}
              {label}
            </label>
          ))}
        </div>
      )}
    </li>
  );
}

/** Numbers of the edits chosen so. */
function chosen(choices: Record<number, Choice>, wanted: Choice): number[] {
  return Object.entries(choices)
    .filter(([, choice]) => choice === wanted)
    .map(([number]) => Number(number))
    .sort((a, b) => a - b);
}

/**
 * The edit model's edits over the window, with the warnings above them. Each fit edit is accepted, rejected or left
 * undecided, and one overlapping an accepted edit keeps its choice dimmed until that is undone; «Записать принятые» hands the choices to `onWrite` and then shows what became of every edit. «Закрыть»,
 * Esc and the backdrop close the list, except while it is written, and focus goes back where it was.
 */
export function EditsModal({
  proposal,
  onWrite,
  onClose,
}: {
  proposal: EditProposal;
  onWrite: (accepted: number[], rejected: number[]) => Promise<EditsWritten>;
  onClose: () => void;
}) {
  const closeButton = useRef<HTMLButtonElement>(null);
  const [choices, setChoices] = useState<Record<number, Choice>>({});
  const [writing, setWriting] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  const [written, setWritten] = useState<EditsWritten | null>(null);
  const writingRef = useRef(false);
  writingRef.current = writing;
  const onCloseRef = useRef(onClose);
  onCloseRef.current = onClose;
  const close = () => {
    if (!writingRef.current) onCloseRef.current();
  };
  const closeRef = useRef(close);
  closeRef.current = close;

  useEffect(() => {
    const returnTo = document.activeElement as HTMLElement | null;
    closeButton.current?.focus();
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") closeRef.current();
    };
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("keydown", onKey);
      returnTo?.focus?.();
    };
  }, []);

  const accepted = chosen(choices, "accepted");
  const outcomes = new Map(written?.edits.map((outcome) => [outcome.number, outcome]));

  async function writeAccepted() {
    if (writing || accepted.length === 0) return;
    setWriting(true);
    setFailure(null);
    try {
      setWritten(await onWrite(accepted, chosen(choices, "rejected")));
    } catch (error) {
      setFailure(errorMessage(error));
    } finally {
      setWriting(false);
    }
  }

  const warnings = written === null ? proposal.warnings : [...proposal.warnings, ...written.warnings];
  return (
    <div className="modal-backdrop" onMouseDown={(event) => event.target === event.currentTarget && close()}>
      <div role="dialog" aria-modal="true" aria-label="Предложенные правки" className="modal">
        <header className="modal-head">
          <p className="modal-path">Предложенные правки</p>
        </header>
        {warnings.map((warning) => (
          <p key={warning} className="hint draft-warning">
            {warning}
          </p>
        ))}
        {written !== null && (
          <p role="status" className="edits-summary">
            {written.summary}
          </p>
        )}
        {proposal.edits.length === 0 ? (
          <p className="chat-empty">В обсуждении нет договорённостей о правках.</p>
        ) : (
          <ol className="edits">
            {proposal.edits.map((edit) => (
              <EditView
                key={edit.number}
                edit={edit}
                choice={choices[edit.number] ?? "undecided"}
                onChoose={(choice) => setChoices((current) => ({ ...current, [edit.number]: choice }))}
                locked={writing}
                blockedBy={edit.overlaps.filter((other) => choices[other] === "accepted")}
                outcome={outcomes.get(edit.number)}
              />
            ))}
          </ol>
        )}
        {failure !== null && (
          <p role="alert" className="error">
            {failure}
          </p>
        )}
        <div className="draft-actions">
          {written === null && proposal.edits.some((edit) => edit.state === "fit") && (
            <button type="button" disabled={writing || accepted.length === 0} onClick={() => void writeAccepted()}>
              {writing ? "Записываю…" : "Записать принятые"}
            </button>
          )}
          <button ref={closeButton} type="button" disabled={writing} onClick={close}>
            Закрыть
          </button>
        </div>
      </div>
    </div>
  );
}
