import { useEffect, useRef, useState } from "react";

import { Edit, EditOutcome, EditProposal, EditsWritten, errorMessage } from "./api";
import { DiffView } from "./diffView";
import { LAYER_NAMES } from "./kinds";

const STATE_LABELS = { stale: "Устарела", refused: "Отброшена" } as const;
const OUTCOME_LABELS = { written: "Записана", rejected: "Отклонена", undecided: "Без решения" } as const;

type Choice = "accepted" | "rejected" | "undecided";
type Decision = Exclude<Choice, "undecided">;
/** Each decision's button: its sign, its label, and the label once pressed. */
const DECISIONS: ReadonlyArray<readonly [Decision, string, string, string]> = [
  ["accepted", "✓", "Принять", "Принята"],
  ["rejected", "✕", "Отклонить", "Отклонена"],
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
 * One edit: its file and layer, its diff, and under it a bar with why it was proposed and on which remark. Before the
 * write a fit one's bar holds the pair «Принять / Отклонить», a pressed one pressed again taking the decision back, both
 * off while an edit it overlaps is accepted; a stale or refused one says why. After the write the bar says what became
 * of the edit.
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
  const decided = outcome === undefined && choice !== "undecided" ? ` edit--${choice}` : "";
  return (
    <li className={`edit edit-${edit.state}${blocked ? " edit-blocked" : ""}${decided}`}>
      <p className="edit-head">
        <span className="edit-number">{edit.number}.</span> <span className="modal-path">{edit.path}</span>
        {edit.layer !== null && <span className="draft-badge">{LAYER_NAMES[edit.layer]}</span>}
      </p>
      {outcome === undefined && edit.state !== "fit" && (
        <p className="hint edit-problem">
          {STATE_LABELS[edit.state]}: {edit.reason}
        </p>
      )}
      {blocked && <p className="hint edit-problem">{overlapNote(blockedBy)}</p>}
      <DiffView blocks={edit.diff} path={edit.path} numbered={edit.state === "fit"} />
      <div className="edit-bar">
        <p className="edit-rationale">
          {edit.rationale} · реплика {edit.remark}
        </p>
        {outcome !== undefined && <OutcomeView outcome={outcome} />}
        {outcome === undefined && edit.state === "fit" && (
          <div role="group" aria-label={`Решение по правке ${edit.number}`} className="edit-decision">
            {DECISIONS.map(([value, sign, label, pressedLabel]) => {
              const pressed = choice === value;
              return (
                <button
                  key={value}
                  type="button"
                  aria-pressed={pressed}
                  className={`edit-decide edit-decide--${value}`}
                  disabled={locked || blocked}
                  onClick={() => onChoose(pressed ? "undecided" : value)}
                >
                  <span aria-hidden="true" className="edit-decide-sign">
                    {sign}
                  </span>
                  {pressed ? pressedLabel : label}
                </button>
              );
            })}
          </div>
        )}
      </div>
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
 * The choices once every fit edit is accepted in order of its number, except one overlapping an edit accepted already,
 * which keeps its choice.
 */
function acceptedAll(edits: Edit[], choices: Record<number, Choice>): Record<number, Choice> {
  const next = { ...choices };
  const accepted = new Set(chosen(choices, "accepted"));
  for (const edit of [...edits].sort((a, b) => a.number - b.number)) {
    if (edit.state !== "fit" || accepted.has(edit.number)) continue;
    if (edit.overlaps.some((other) => accepted.has(other))) continue;
    next[edit.number] = "accepted";
    accepted.add(edit.number);
  }
  return next;
}

/**
 * The edit model's edits over the window, with the warnings above them and the tally of the decisions in its head. Each
 * fit edit is accepted, rejected or left undecided, one by one or all at once («Принять все»), and one overlapping an
 * accepted edit keeps its choice off until that is undone; «Записать принятые» hands the choices to `onWrite` and then
 * shows what became of every edit. «Закрыть», Esc and the backdrop close the list, except while it is written, and focus
 * goes back where it was.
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
  const rejected = chosen(choices, "rejected");
  const fit = proposal.edits.filter((edit) => edit.state === "fit").length;
  const outcomes = new Map(written?.edits.map((outcome) => [outcome.number, outcome]));

  async function writeAccepted() {
    if (writing || accepted.length === 0) return;
    setWriting(true);
    setFailure(null);
    try {
      setWritten(await onWrite(accepted, rejected));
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
        <header className="modal-head edits-head">
          <div className="edits-titles">
            <p className="modal-path">Предложенные правки</p>
            {fit > 0 && (
              <p className="edits-tally">
                Принято {accepted.length} из {fit} · отклонено {rejected.length}
              </p>
            )}
          </div>
          {written === null && fit > 0 && (
            <button
              type="button"
              className="button-quiet"
              disabled={writing}
              onClick={() => setChoices((current) => acceptedAll(proposal.edits, current))}
            >
              Принять все
            </button>
          )}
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
          {written === null && fit > 0 && (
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
