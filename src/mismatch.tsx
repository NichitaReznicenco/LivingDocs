import { Fragment, ReactNode, Ref } from "react";

import type { Layer, MismatchItem } from "./api";
import { LAYER_NAMES, MISMATCH_KIND_NAMES } from "./kinds";

const UNKNOWN_KIND = "Несоответствие";

type PluralForms = [one: string, few: string, many: string];

/** "1 находка", "3 находки", "5 находок", "11 находок". */
export function counted(count: number, [one, few, many]: PluralForms): string {
  const tens = count % 100;
  const ones = count % 10;
  if (ones === 1 && tens !== 11) return `${count} ${one}`;
  if (ones >= 2 && ones <= 4 && (tens < 12 || tens > 14)) return `${count} ${few}`;
  return `${count} ${many}`;
}

/** The notebook's footnote marks, "[2]", "[2, 5]", "[5-7]", with the space before them; a Markdown link's text is not one. */
const FOOTNOTE_MARK = /\s*\[\d+(?:\s*[,–-]\s*\d+)*\](?!\()/g;

const CODE = /(```[\s\S]*?```|`[^`\n]*`)/;

/** An item's text without the notebook's footnotes: its places are quoted beside it. An index in quoted code is none. */
function withoutFootnotes(text: string): string {
  return text
    .split(CODE)
    .map((part, index) => (index % 2 === 0 ? part.replace(FOOTNOTE_MARK, "") : part))
    .join("");
}

export function mismatchTitle(item: MismatchItem): string {
  return item.kind === null ? UNKNOWN_KIND : MISMATCH_KIND_NAMES[item.kind];
}

/** An item's text for under its title: no footnotes, and not the kind the notebook starts it with, as the core does. */
export function mismatchText(item: MismatchItem): string {
  const text = withoutFootnotes(item.text).trim();
  if (item.kind === null) return text;
  const words = MISMATCH_KIND_NAMES[item.kind].split(" ").join("[\\s*_]+");
  const told = text.replace(new RegExp(`^[\\s*_#]*${words}(?!\\p{L})[\\s*_:.—–-]*`, "iu"), "");
  return told === text ? text : told.charAt(0).toUpperCase() + told.slice(1);
}

const HEADING_MARK = /^#{1,6}\s+/gm;

/** Text of the notebook with its bold and code laid out, a heading as plain text. */
export function Told({ text }: { text: string }) {
  return text.replace(HEADING_MARK, "").split(/(\*\*[^*]+\*\*|`[^`]+`)/).map((part, index) => {
    if (index % 2 === 0) return part;
    return part.startsWith("**") ? <strong key={index}>{part.slice(2, -2)}</strong> : <code key={index}>{part.slice(1, -1)}</code>;
  });
}

type Located = { layer: Layer; path: string };
type LayerGroup<T> = { layer: Layer; files: { path: string; places: T[] }[] };

/** The places by layer and file, each named once, in the order they come; `first` layers lead, with places or without. */
export function byLayer<T extends Located>(places: T[], first: Layer[] = []): LayerGroup<T>[] {
  const layers = [...new Set([...first, ...places.map((place) => place.layer)])];
  return layers.map((layer) => {
    const own = places.filter((place) => place.layer === layer);
    const paths = [...new Set(own.map((place) => place.path))];
    return { layer, files: paths.map((path) => ({ path, places: own.filter((place) => place.path === path) })) };
  });
}

/** The frame of a card: what is wrong, then what tells it. The same in an opened file, in the chat and on the report's page. */
export function MismatchCard({
  title,
  aside,
  tone = "error",
  cardRef,
  id,
  onFold,
  children,
}: {
  title: string;
  aside?: string;
  tone?: "error" | "warning";
  cardRef?: Ref<HTMLDivElement>;
  id?: number;
  onFold?: () => void;
  children: ReactNode;
}) {
  return (
    <div ref={cardRef} role="group" aria-label={title} data-card={id} className={`problem-card problem-card--${tone}`}>
      <div className="problem-head">
        <span aria-hidden="true" className="problem-sign">
          !
        </span>
        <b>{title}</b>
        {aside !== undefined && <span className="problem-aside">{aside}</span>}
        {onFold && (
          <button
            type="button"
            className="problem-fold"
            aria-label="Свернуть пояснение"
            onClick={(event) => {
              /* The card floating over the text opens in it by a click anywhere else on it. */
              event.stopPropagation();
              onFold();
            }}
          >
            <svg aria-hidden="true" width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
              <path d="M4 10l4-4 4 4" />
            </svg>
          </button>
        )}
      </div>
      {children}
    </div>
  );
}

function Differs() {
  return (
    <span className="problem-differs" role="img" aria-label="расходится с">
      ≠
    </span>
  );
}

/** A layer's block: its name and its files once, `render` drawing a file's places. */
function LayerSide<T extends Located>({ group, render }: { group: LayerGroup<T>; render: (places: T[]) => ReactNode }) {
  return (
    <section aria-label={LAYER_NAMES[group.layer]} className="problem-side">
      <span className={`problem-layer problem-layer--${group.layer}`}>{LAYER_NAMES[group.layer]}</span>
      {group.files.length === 0 && <p className="problem-absent">Соответствующей строки нет — в этом слое об этом ничего не сказано</p>}
      {group.files.map(({ path, places }) => (
        <Fragment key={path}>
          <span className="problem-at" title={path}>
            {path.split("/").pop()}
          </span>
          {render(places)}
        </Fragment>
      ))}
    </section>
  );
}

/** The first layer set against the others, a block for each; `stacked` puts the two sides one under the other. */
export function MismatchSides<T extends Located>({
  groups: [own, ...others],
  render,
  stacked = false,
}: {
  groups: LayerGroup<T>[];
  render: (places: T[]) => ReactNode;
  stacked?: boolean;
}) {
  if (own === undefined) return <p className="problem-absent">без точных строк</p>;
  return (
    <div className={`problem-sides${others.length === 0 || stacked ? " problem-sides--one" : ""}`}>
      <LayerSide group={own} render={render} />
      {others.length > 0 && (
        <>
          <Differs />
          <div className="problem-others">
            {others.map((group) => (
              <LayerSide key={group.layer} group={group} render={render} />
            ))}
          </div>
        </>
      )}
    </div>
  );
}

/** What a mismatch sharing its place with others is set against, with the sign; nothing when it is one-sided. */
export function MismatchAgainst<T extends Located>({
  title,
  text,
  groups,
  render,
  current,
}: {
  title: string | null;
  text: string;
  groups: LayerGroup<T>[];
  render: (places: T[]) => ReactNode;
  current: boolean;
}) {
  return (
    <li className="problem-against" aria-current={current ? "true" : undefined}>
      {groups.length > 0 && <Differs />}
      <div>
        {title !== null && <b>{title}</b>}
        {groups.map((group) => (
          <LayerSide key={group.layer} group={group} render={render} />
        ))}
        <p>
          <Told text={text} />
        </p>
      </div>
    </li>
  );
}

/** A quoted line with its number, or the page of a PDF; `now` lights the one the card is opened at. */
export function QuotedLine({
  label,
  layer,
  quote,
  now = false,
  open,
}: {
  label: string;
  layer: Layer;
  quote: string;
  now?: boolean;
  open?: { name: string; run: () => void };
}) {
  const body = (
    <>
      <span className="problem-number">{label}</span>{" "}
      <q className={layer === "code" ? "problem-quote problem-quote--code" : "problem-quote"}>{quote}</q>
    </>
  );
  return open ? (
    <button type="button" className="problem-line" aria-label={open.name} title={open.name} onClick={open.run}>
      {body}
    </button>
  ) : (
    <div className="problem-line" aria-current={now ? "true" : undefined}>
      {body}
    </div>
  );
}
