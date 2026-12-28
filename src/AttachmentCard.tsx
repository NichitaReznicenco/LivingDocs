import { ReactNode, useEffect, useRef, useState } from "react";

import type { Attachment, Mismatch } from "./api";
import { ActionIcon } from "./ActionTile";
import { LAYER_NAMES } from "./kinds";
import { firstWords, MarkdownView } from "./markdown";
import { kindTitle, layersOf, NoPlaces, Told } from "./mismatch";

/** What a card says: its words, what it is, and the rest behind «подробнее»; `more` is null when the words are all. */
type Content = { words: string; what: string; more: ReactNode | null };

/** What each layer says of a mismatch, its quotes line by line. */
function LayerWords({ mismatch }: { mismatch: Mismatch }) {
  return layersOf(mismatch, mismatch.places).map(({ layer, files, unplaced }) => (
    <div key={layer} className="attachment-layer">
      <span className={`problem-layer problem-layer--${layer}`}>{LAYER_NAMES[layer]}</span>
      {files.length === 0 && <NoPlaces unplaced={unplaced} />}
      {files.flatMap(({ places }) => places).map((place, index) => (
        <p key={index} className={layer === "code" ? "attachment-code" : undefined}>
          {place.cited_text.trim()}
        </p>
      ))}
    </div>
  ));
}

function contentOf(attachment: Attachment): Content {
  if (attachment.kind === "mismatch") {
    const { mismatch } = attachment;
    return {
      words: mismatch.text,
      what: kindTitle(mismatch.kind),
      more: layersOf(mismatch, mismatch.places).length === 0 ? null : <LayerWords mismatch={mismatch} />,
    };
  }
  const what = "Шаг сводки";
  const text = attachment.text.trim();
  if (attachment.title !== null) return { words: attachment.title, what, more: text === "" ? null : <MarkdownView text={text} /> };
  const { words, all } = firstWords(text);
  return { words, what, more: all ? null : <MarkdownView text={text} /> };
}

function Card({ attachment, onRemove }: { attachment: Attachment; onRemove?: () => void }) {
  const [open, setOpen] = useState(false);
  const card = useRef<HTMLLIElement>(null);
  /** Unfolded at the chat's end, it would run under the field. */
  useEffect(() => {
    if (open) card.current?.scrollIntoView?.({ block: "nearest" });
  }, [open]);
  const { words, what, more } = contentOf(attachment);
  const text = (
    <>
      <b className={more !== null && !open ? "attachment-words attachment-words--cut" : "attachment-words"}>
        <Told text={words} />
      </b>
      <span className="attachment-what">
        {what}
        {more !== null && ` · ${open ? "свернуть" : "подробнее"}`}
      </span>
    </>
  );
  return (
    <li ref={card} className="attachment-card">
      <div className="attachment-head">
        <span aria-hidden="true" className={`feed-icon attachment-icon feed-icon--${attachment.kind === "step" ? "summary" : "report"}`}>
          <ActionIcon kind={attachment.kind === "step" ? "sum" : "report"} size={18} />
        </span>
        {more === null ? (
          <div className="attachment-text">{text}</div>
        ) : (
          <button type="button" className="attachment-text" aria-expanded={open} onClick={() => setOpen(!open)}>
            {text}
          </button>
        )}
        {onRemove !== undefined && (
          <button type="button" className="icon-button" aria-label={`Убрать: ${words}`} title="Убрать" onClick={onRemove}>
            <svg aria-hidden="true" width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.4" strokeLinecap="round">
              <path d="M6 6l12 12M18 6 6 18" />
            </svg>
          </button>
        )}
      </div>
      {open && more !== null && <div className="attachment-more">{more}</div>}
    </li>
  );
}

/**
 * What «Обсудить» took, as cards in the chat: waiting for a question at its end, each to be taken off by `onRemove`, then
 * above the question they went with.
 */
export function AttachmentCards({ attached, onRemove }: { attached: Attachment[]; onRemove?: (index: number) => void }) {
  if (attached.length === 0) return null;
  return (
    <ul aria-label="Прикреплено к вопросу" className="attachment-cards">
      {attached.map((attachment, index) => (
        <Card key={JSON.stringify(attachment)} attachment={attachment} onRemove={onRemove && (() => onRemove(index))} />
      ))}
    </ul>
  );
}
