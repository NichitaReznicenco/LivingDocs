import { FocusEvent, FormEvent, KeyboardEvent, ReactNode, useEffect, useId, useRef, useState } from "react";

import { errorMessage } from "./api";
import type { Decided, Layer, Place, Verdict } from "./api";
import { kindTitle, LayerChoice, LayerGroup, LayerRow, layersOf, Located, MismatchCard, MismatchSides, placeLines, QuotedLine, Told } from "./mismatch";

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

/** Esc folds the field of one's own answer, not the window it stands in. */
function onEscape(event: KeyboardEvent, fold: () => void) {
  if (event.key !== "Escape") return;
  event.nativeEvent.stopImmediatePropagation();
  event.stopPropagation();
  fold();
}

/**
 * «Кто прав?» as one list of choices: a row for each layer, then «Свой ответ» for when none is right. The answer is
 * typed in its own row; while it is, the choice stands there and no layer shows as picked. Leaving the field keeps what
 * is typed, so what the row shows is what is sent; Esc, or a field left empty, brings back the choice that stood before.
 */
export function VerdictRows<T extends Located>({
  groups,
  render,
  onOpenFile,
  verdict,
  held = false,
  onDecide,
}: {
  groups: LayerGroup<T>[];
  render: (places: T[]) => ReactNode;
  onOpenFile: (first: T) => void;
  verdict: Verdict | null;
  held?: boolean;
  onDecide: (verdict: Verdict) => void;
}) {
  const radio = useId();
  const [typed, setTyped] = useState<string | null>(null);
  const ownChoice = useRef<HTMLInputElement>(null);
  /** The field is being folded by a key or a button, so its loss of focus keeps nothing. */
  const folding = useRef(false);
  const own = verdict?.by === "own" ? verdict.text : null;
  const layers = layerChoice(verdict, onDecide, held);
  const choice: LayerChoice = {
    ...layers,
    picked: typed === null ? layers.picked : null,
    pick: (layer) => {
      setTyped(null);
      if (layers.picked !== layer) layers.pick(layer);
    },
  };
  const ownPicked = own !== null || typed !== null;

  function fold() {
    folding.current = true;
    setTyped(null);
    ownChoice.current?.focus();
    folding.current = false;
  }

  function keepTyped() {
    const text = typed?.trim() ?? "";
    if (text !== "" && text !== own) onDecide({ by: "own", text });
  }

  function keep(event: FormEvent) {
    event.preventDefault();
    keepTyped();
    fold();
  }

  /** The focus went elsewhere in the window, not to «Готово» and not to another program. */
  function leave(event: FocusEvent<HTMLFormElement>) {
    if (folding.current || event.currentTarget.contains(event.relatedTarget) || document.activeElement === event.target) return;
    keepTyped();
    setTyped(null);
  }

  return (
    <>
      {groups.length === 0 && <p className="problem-absent">без точных строк</p>}
      <div role="radiogroup" aria-label="Кто прав?" className="verdict-rows">
        {groups.map((group) => (
          <LayerRow key={group.layer} group={group} render={render} onOpenFile={onOpenFile} choice={choice} radio={radio} />
        ))}
        <div className={`verdict-row verdict-row--own${ownPicked ? " verdict-row--picked" : ""}`}>
          <label className="verdict-name">
            <input
              ref={ownChoice}
              type="radio"
              name={radio}
              aria-label="Свой ответ"
              checked={ownPicked}
              disabled={held}
              onChange={() => setTyped(own ?? "")}
              onClick={() => typed === null && own !== null && setTyped(own)}
            />
            <span>свой ответ</span>
          </label>
          {typed === null ? (
            <button type="button" tabIndex={-1} className="verdict-own" disabled={held} onClick={() => setTyped(own ?? "")}>
              {own ?? "Никто не прав: напишу, как должно быть"}
            </button>
          ) : (
            <form className="verdict-own-form" onSubmit={keep} onBlur={leave} onKeyDown={(event) => onEscape(event, fold)}>
              <input autoFocus aria-label="Как должно быть?" placeholder="Как должно быть?" value={typed} onChange={(event) => setTyped(event.currentTarget.value)} />
              <button type="submit" className="button-primary" disabled={held || typed.trim() === ""}>
                Готово
              </button>
            </form>
          )}
        </div>
      </div>
    </>
  );
}

/** «Свой ответ…»: unfolds a field for how it is to be when no layer has it right. */
export function OwnVerdict({ verdict, held = false, onDecide }: { verdict: Verdict | null; held?: boolean; onDecide: (verdict: Verdict) => void }) {
  const [text, setText] = useState<string | null>(null);
  if (text === null) {
    return (
      <button type="button" className="button-quiet" disabled={held} onClick={() => setText(verdict?.by === "own" ? verdict.text : "")}>
        Свой ответ…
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
      onKeyDown={(event) => onEscape(event, () => setText(null))}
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
