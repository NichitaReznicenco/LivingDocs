import { Fragment, ReactNode, Ref, useId } from "react";

import type { Layer, Mismatch, MismatchKind, Place } from "./api";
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

export function kindTitle(kind: MismatchKind | null): string {
  return kind === null ? UNKNOWN_KIND : MISMATCH_KIND_NAMES[kind];
}

const HEADING_MARK = /^#{1,6}\s+/gm;

/** Text of the notebook with its bold and code laid out, a heading as plain text. */
export function Told({ text }: { text: string }) {
  return text.replace(HEADING_MARK, "").split(/(\*\*[^*]+\*\*|`[^`]+`)/).map((part, index) => {
    if (index % 2 === 0) return part;
    return part.startsWith("**") ? <strong key={index}>{part.slice(2, -2)}</strong> : <code key={index}>{part.slice(1, -1)}</code>;
  });
}

export type Located = { layer: Layer; path: string };
/** A layer's files with its places; one without any keeps silent, unless `unplaced`: it was quoted and the place not found. */
export type LayerGroup<T> = { layer: Layer; files: { path: string; places: T[] }[]; unplaced?: boolean };

/** What stands in place of a layer's quotes when there are none. */
export function NoPlaces({ unplaced = false }: { unplaced?: boolean }) {
  return <p className="problem-absent">{unplaced ? "Место не найдено" : "Об этом ничего не сказано"}</p>;
}

/** The places by layer and file, each named once, in the order they come; `first` layers lead, with places or without. */
export function byLayer<T extends Located>(places: T[], first: Layer[] = []): LayerGroup<T>[] {
  const layers = [...new Set([...first, ...places.map((place) => place.layer)])];
  return layers.map((layer) => {
    const own = places.filter((place) => place.layer === layer);
    const paths = [...new Set(own.map((place) => place.path))];
    return { layer, files: paths.map((path) => ({ path, places: own.filter((place) => place.path === path) })) };
  });
}

const LAYER_ORDER: readonly Layer[] = ["client", "tech_docs", "code"];

/**
 * A mismatch by layer, from the client's word to the code, a file's lines from top to bottom, the silent layers and those
 * whose place was not found empty.
 */
export function layersOf<T extends Place>({ silent, unplaced = [] }: Mismatch, places: T[]): LayerGroup<T>[] {
  const without = [...silent, ...unplaced];
  if (places.length === 0 && unplaced.length === 0) return [];
  const named = LAYER_ORDER.filter((layer) => without.includes(layer) || places.some((place) => place.layer === layer));
  const fromTop = [...places].sort((a, b) => (a.page ?? 0) - (b.page ?? 0) || a.line_from - b.line_from);
  return byLayer(fromTop, named).map((group) => (unplaced.includes(group.layer) ? { ...group, unplaced: true } : group));
}

/** "3", "3–4", or "стр. 2" in a PDF. */
export function placeLines(place: Pick<Place, "page" | "line_from" | "line_to">): string {
  if (place.page !== undefined) return `стр. ${place.page}`;
  return place.line_from === place.line_to ? String(place.line_from) : `${place.line_from}–${place.line_to}`;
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

/** Which layer of a mismatch is right: the one picked, null while none is, and how to pick; `held` while it is kept. */
export type LayerChoice = { picked: Layer | null; pick: (layer: Layer) => void; held?: boolean };

/** What a layer's block can do beside showing its quotes: open a file at its first place, and be picked as right. */
type SideActions<T> = { onOpenFile?: (first: T) => void; choice?: LayerChoice };

/** A file's name by its path; with `onOpen` it opens the file. */
function FileName({ path, onOpen }: { path: string; onOpen?: () => void }) {
  const file = path.split("/").pop();
  if (onOpen === undefined) {
    return (
      <span className="problem-at" title={path}>
        {file}
      </span>
    );
  }
  return (
    <button type="button" className="problem-at problem-at--open" title={`${path} — открыть`} onClick={onOpen}>
      {file}
    </button>
  );
}

/** A layer's block: its name and its files once, `render` drawing a file's places. */
function LayerSide<T extends Located>({
  group,
  render,
  onOpenFile,
  choice,
  radio,
}: { group: LayerGroup<T>; render: (places: T[]) => ReactNode; radio?: string } & SideActions<T>) {
  const name = LAYER_NAMES[group.layer];
  const picked = choice?.picked === group.layer;
  return (
    <section aria-label={name} className={`problem-side${picked ? " problem-side--picked" : ""}`}>
      <span className={`problem-layer problem-layer--${group.layer}`}>{name}</span>
      {group.files.length === 0 && <NoPlaces unplaced={group.unplaced} />}
      {group.files.map(({ path, places }) => (
        <Fragment key={path}>
          <FileName path={path} onOpen={onOpenFile && (() => onOpenFile(places[0]))} />
          {render(places)}
        </Fragment>
      ))}
      {choice !== undefined && (
        <label className="problem-pick">
          <input
            type="radio"
            name={radio}
            aria-label={`Верно: ${name}`}
            checked={picked}
            disabled={choice.held}
            onChange={() => choice.pick(group.layer)}
          />
          {picked ? "Верно так" : "Выбрать"}
        </label>
      )}
    </section>
  );
}

/** The first layer set against the others, a block for each. */
export function MismatchSides<T extends Located>({
  groups: [own, ...others],
  render,
  ...actions
}: { groups: LayerGroup<T>[]; render: (places: T[]) => ReactNode } & SideActions<T>) {
  const radio = useId();
  if (own === undefined) return <p className="problem-absent">без точных строк</p>;
  return (
    <div className={`problem-sides${others.length === 0 ? " problem-sides--one" : ""}`}>
      <LayerSide group={own} render={render} radio={radio} {...actions} />
      {others.length > 0 && (
        <>
          <Differs />
          <div className="problem-others">
            {others.map((group) => (
              <LayerSide key={group.layer} group={group} render={render} radio={radio} {...actions} />
            ))}
          </div>
        </>
      )}
    </div>
  );
}

/** What has a click of its own in a layer's row; anywhere else a click picks the layer. */
const OWN_CLICK = "button, label, input";

/**
 * A layer as a row of «Кто прав?»: its name with the choice, its quotes one under another and their file at the end.
 * `radio` names the group the choice belongs to.
 */
export function LayerRow<T extends Located>({
  group: { layer, files, unplaced },
  render,
  onOpenFile,
  choice,
  radio,
}: {
  group: LayerGroup<T>;
  render: (places: T[]) => ReactNode;
  onOpenFile: (first: T) => void;
  choice: LayerChoice;
  radio: string;
}) {
  const name = LAYER_NAMES[layer];
  const picked = choice.picked === layer;
  return (
    <section
      aria-label={name}
      className={`verdict-row${picked ? " verdict-row--picked" : ""}`}
      onClick={(event) => {
        if (!choice.held && !(event.target as Element).closest(OWN_CLICK)) choice.pick(layer);
      }}
    >
      <label className="verdict-name">
        <input type="radio" name={radio} aria-label={`Верно: ${name}`} checked={picked} disabled={choice.held} onChange={() => choice.pick(layer)} />
        <span className={`problem-layer problem-layer--${layer}`}>{name}</span>
      </label>
      <div className="verdict-files">
        {files.length === 0 && <NoPlaces unplaced={unplaced} />}
        {files.map(({ path, places }) => (
          <div key={path} className="verdict-file">
            <div>{render(places)}</div>
            <FileName path={path} onOpen={() => onOpenFile(places[0])} />
          </div>
        ))}
      </div>
    </section>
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
