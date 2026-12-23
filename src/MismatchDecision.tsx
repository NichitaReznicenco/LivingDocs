import { FormEvent, useEffect, useState } from "react";

import { errorMessage } from "./api";
import type { Decided, Layer, Place, Verdict } from "./api";
import { kindTitle, layersOf, LayerChoice, MismatchCard, MismatchSides, placeLines, QuotedLine, Told } from "./mismatch";

const RIGHT_LAYER: Record<Layer, string> = {
  client: "верно у заказчика",
  tech_docs: "верно в технической документации",
  code: "верно в коде",
};

/** «верно у заказчика», or the person's own words. */
export function verdictLabel(verdict: Verdict): string {
  return verdict.by === "layer" ? RIGHT_LAYER[verdict.layer] : verdict.text;
}

/** The layers of a mismatch as a choice of the right one; words of one's own pick none of them. */
export function layerChoice(verdict: Verdict | null, onDecide: (verdict: Verdict) => void, held = false): LayerChoice {
  return {
    picked: verdict?.by === "layer" ? verdict.layer : null,
    pick: (layer) => onDecide({ by: "layer", layer }),
    held,
  };
}

/** «Иначе…»: unfolds a field for how it is to be when no layer has it right. */
export function OwnVerdict({ verdict, held = false, onDecide }: { verdict: Verdict | null; held?: boolean; onDecide: (verdict: Verdict) => void }) {
  const [text, setText] = useState<string | null>(null);
  if (text === null) {
    return (
      <button type="button" className="button-quiet" disabled={held} onClick={() => setText(verdict?.by === "own" ? verdict.text : "")}>
        Иначе…
      </button>
    );
  }
  function save(event: FormEvent) {
    event.preventDefault();
    if (text === null || text.trim() === "") return;
    onDecide({ by: "own", text: text.trim() });
    setText(null);
  }
  return (
    <form
      className="own-verdict"
      onSubmit={save}
      onKeyDown={(event) => {
        if (event.key !== "Escape") return;
        /* Esc folds the field, not the window it stands in. */
        event.nativeEvent.stopImmediatePropagation();
        event.stopPropagation();
        setText(null);
      }}
    >
      <input autoFocus aria-label="Как должно быть?" placeholder="Как должно быть?" value={text} onChange={(event) => setText(event.currentTarget.value)} />
      <button type="submit" className="button-primary" disabled={held || text.trim() === ""}>
        Готово
      </button>
      <button type="button" className="button-quiet" onClick={() => setText(null)}>
        Отмена
      </button>
    </form>
  );
}

/**
 * A mismatch in the chat: its layers against each other, «Кто прав?» with the word that stands on it, and «Обсудить».
 * `onDecide` keeps the word in the chat; one it could not keep is told on the card. `held` while the chat is busy.
 */
export function DecisionCard({
  decided: { mismatch, verdict },
  held = false,
  onOpen,
  onDecide,
  onDiscuss,
}: {
  decided: Decided;
  held?: boolean;
  onOpen: (place: Place) => void;
  onDecide: (verdict: Verdict) => Promise<void>;
  onDiscuss: () => void;
}) {
  /** The word just picked: shown until the chat, read again, brings the one that stands. */
  const [picked, setPicked] = useState<Verdict | null>(null);
  const [keeping, setKeeping] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  const shown = picked ?? verdict ?? null;
  const busy = held || keeping;
  useEffect(() => setPicked(null), [verdict]);

  async function decide(next: Verdict) {
    setPicked(next);
    setKeeping(true);
    setFailure(null);
    try {
      await onDecide(next);
    } catch (error) {
      setPicked(null);
      setFailure(errorMessage(error));
    } finally {
      setKeeping(false);
    }
  }

  return (
    <MismatchCard title={`${kindTitle(mismatch.kind)}. Кто прав?`}>
      <p>
        <Told text={mismatch.text} />
      </p>
      <MismatchSides
        groups={layersOf(mismatch, mismatch.places)}
        onOpenFile={onOpen}
        choice={layerChoice(shown, (next) => void decide(next), busy)}
        render={(places) =>
          places.map((place, index) => {
            const lines = placeLines(place);
            const name = `${place.path}${place.page === undefined ? ":" : ", "}${lines} — открыть`;
            return <QuotedLine key={index} label={lines} layer={place.layer} quote={place.cited_text.trim()} open={{ name, run: () => onOpen(place) }} />;
          })
        }
      />
      {failure !== null && (
        <p role="alert" className="error">
          {failure}
        </p>
      )}
      <div className="problem-foot decision-foot">
        <span className="decision-word">{shown !== null && `Договорённость: ${verdictLabel(shown)}`}</span>
        <OwnVerdict verdict={shown} held={busy} onDecide={(next) => void decide(next)} />
        <button type="button" className="button-quiet" onClick={onDiscuss}>
          Обсудить
        </button>
      </div>
    </MismatchCard>
  );
}
