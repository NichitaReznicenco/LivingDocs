import { ReactNode, Ref, useContext, useImperativeHandle, useLayoutEffect, useMemo, useRef } from "react";
import { defaultKeymap, history, historyKeymap, indentWithTab, isolateHistory } from "@codemirror/commands";
import { bracketMatching, indentOnInput, indentUnit } from "@codemirror/language";
import { Chunk, diff } from "@codemirror/merge";
import { search, searchKeymap } from "@codemirror/search";
import { Compartment, EditorState, Extension, RangeSet, StateEffect, StateField, Text } from "@codemirror/state";
import { Decoration, DecorationSet, EditorView, GutterMarker, gutterLineClass, keymap, lineNumbers, WidgetType } from "@codemirror/view";

import { COLOURS, languageFor } from "./editorLanguages";
import { litRuns, Mark, placeClass, PlacesShown, ProblemsContext, Shift } from "./marks";

/** What the window asks of the editor; offsets are of the text as it is typed now. */
export type EditorHandle = {
  /** The text as it is typed now: `onChange` tells it at once, but what it draws comes a moment later. */
  text: () => string;
  /** Brings the text at `offset` to the middle of the view and puts the cursor there. */
  show: (offset: number) => void;
  /** Types `symbol` at `offset` and gives the keyboard to the text. */
  insert: (offset: number, symbol: string) => void;
  /**
   * Makes the text `text` in one step of undo of its own, changing only what differs, so the cursor and the marks stay on
   * their words.
   */
  retype: (text: string) => void;
  focus: () => void;
  /** Where the line at `offset` begins on the screen, seen or not. */
  topOf: (offset: number) => number;
};

/** The pointer over the text and its clicks, told with the element they are at, which the page outside does not see. */
export type PointerEvents = Record<"onMouseOver" | "onMouseOut" | "onClick", (event: { target: EventTarget | null }) => void>;

/** The room for the cards of one line: the place they tell of, and how tall they are. */
type Room = { at: number; height: number };

const setMarks = StateEffect.define<DecorationSet>();
const setRooms = StateEffect.define<Room[]>();
const setSaved = StateEffect.define<Text>();

/** The quote and the places of problems, kept on their words while the text is typed until told anew. */
const markField = StateField.define<DecorationSet>({
  create: () => Decoration.none,
  update(shown, transaction) {
    const told = transaction.effects.find((effect) => effect.is(setMarks));
    return told ? told.value : shown.map(transaction.changes);
  },
  provide: (field) => EditorView.decorations.from(field),
});

function decorated(marks: Mark[], shown: PlacesShown): DecorationSet {
  return Decoration.set(
    litRuns(marks).map(({ from, to, lit: { quoted, problems } }) =>
      Decoration.mark({
        tagName: quoted ? "mark" : "span",
        class: problems.length > 0 ? placeClass(problems, shown) : undefined,
        attributes: problems.length > 0 ? { "data-problems": problems.join(" ") } : undefined,
      }).range(from, to),
    ),
  );
}

class RoomWidget extends WidgetType {
  constructor(readonly height: number) {
    super();
  }
  eq(other: RoomWidget) {
    return other.height === this.height;
  }
  get estimatedHeight() {
    return this.height;
  }
  toDOM() {
    const room = document.createElement("div");
    room.style.height = `${this.height}px`;
    return room;
  }
}

/**
 * An empty block under each line with open cards. It stands before the start of the next line: after the end of its own
 * one, it would swallow the line break there as soon as something is typed. The last line has none after it.
 */
function roomsUnderLines(rooms: Room[], text: Text): DecorationSet {
  return Decoration.set(
    rooms.flatMap(({ at, height }) => {
      const line = text.lineAt(at);
      if (line.number === text.lines) return [];
      return [Decoration.widget({ widget: new RoomWidget(height), block: true, side: -1 }).range(line.to + 1)];
    }),
    true,
  );
}

const roomField = StateField.define<{ rooms: Room[]; shown: DecorationSet }>({
  create: () => ({ rooms: [], shown: Decoration.none }),
  update(kept, transaction) {
    const told = transaction.effects.find((effect) => effect.is(setRooms));
    if (!told && !transaction.docChanged) return kept;
    const rooms = told ? told.value : kept.rooms.map((room) => ({ ...room, at: transaction.changes.mapPos(room.at, 1) }));
    return { rooms, shown: roomsUnderLines(rooms, transaction.newDoc) };
  },
  provide: (field) => EditorView.decorations.from(field, ({ shown }) => shown),
});

class LineClass extends GutterMarker {
  constructor(readonly elementClass: string) {
    super();
  }
}
const CHANGED = new LineClass("is-changed");
/** On the line that follows lines taken out, or the last one when they were at the end. */
const TAKEN_OUT = new LineClass("is-after-removed");

/** The lines changed since the file was saved, compared as they are typed. */
const changeField = StateField.define<{ saved: Text; chunks: readonly Chunk[]; lines: RangeSet<GutterMarker> }>({
  create: (state) => ({ saved: state.doc, chunks: [], lines: RangeSet.empty }),
  update(kept, transaction) {
    const text = transaction.newDoc;
    const told = transaction.effects.find((effect) => effect.is(setSaved));
    if (told) return compared(told.value, Chunk.build(told.value, text), text);
    if (!transaction.docChanged) return kept;
    return compared(kept.saved, Chunk.updateB(kept.chunks, kept.saved, text, transaction.changes), text);
  },
  provide: (field) => gutterLineClass.from(field, ({ lines }) => lines),
});

function compared(saved: Text, chunks: readonly Chunk[], text: Text) {
  const marked = chunks.flatMap(({ fromB, toB }) => {
    if (fromB === toB) return [TAKEN_OUT.range(text.lineAt(Math.min(fromB, text.length)).from)];
    const lines = [];
    for (let at = fromB; at < toB && at <= text.length; at = text.lineAt(at).to + 1) lines.push(CHANGED.range(at));
    return lines;
  });
  return { saved, chunks, lines: RangeSet.of(marked, true) };
}

const PHRASES = {
  Find: "Найти",
  Replace: "Заменить на",
  next: "далее",
  previous: "назад",
  all: "все",
  "match case": "с учётом регистра",
  regexp: "регулярное выражение",
  "by word": "слово целиком",
  replace: "заменить",
  "replace all": "заменить все",
  close: "закрыть",
  "current match": "совпадение",
  "on line": "в строке",
  "replaced match on line $": "заменено в строке $",
  "replaced $ matches": "заменено совпадений: $",
  "Go to line": "Перейти к строке",
  go: "перейти",
};

const THEME = EditorView.theme({
  "&": { color: "var(--fg)", fontSize: "13px" },
  "&.cm-focused": { outline: "none" },
  ".cm-scroller": { fontFamily: '"JetBrains Mono", Consolas, monospace', lineHeight: "20px", overflow: "visible" },
  ".cm-content": { padding: "8px 0", caretColor: "var(--fg)" },
  ".cm-line": { padding: "0 16px 0 0" },
  ".cm-gutters": { border: "none", backgroundColor: "transparent", color: "var(--fg3)" },
  ".cm-lineNumbers .cm-gutterElement": { boxSizing: "border-box", minWidth: "60px", padding: "0 16px 0 0" },
  ".cm-gutterElement.is-changed": { background: "linear-gradient(var(--accent), var(--accent)) right 6px top / 3px 100% no-repeat" },
  ".cm-gutterElement.is-after-removed": { background: "linear-gradient(var(--bad), var(--bad)) right 4px top / 7px 3px no-repeat" },
  mark: { borderRadius: "3px", backgroundColor: "var(--quote)", color: "var(--quote-fg)", boxShadow: "0 0 0 2px var(--quote-edge)" },
  ".problem": {
    textDecoration: "underline wavy var(--bad) 1.5px",
    textDecorationSkipInk: "none",
    textUnderlineOffset: "4px",
  },
  ".problem--warning": { textDecorationColor: "var(--warn)" },
  ".problem--kin, .problem:hover": { backgroundColor: "color-mix(in srgb, var(--bad) 10%, transparent)" },
  ".problem--warning.problem--kin, .problem--warning:hover": { backgroundColor: "color-mix(in srgb, var(--warn) 10%, transparent)" },
  ".problem--at, .problem--at:hover": { backgroundColor: "var(--quote)", color: "var(--quote-fg)" },
  "&.cm-focused .cm-matchingBracket": { backgroundColor: "color-mix(in srgb, var(--accent) 22%, transparent)" },
  "&.cm-focused .cm-nonmatchingBracket": { backgroundColor: "color-mix(in srgb, var(--bad) 22%, transparent)" },
  ".cm-searchMatch": { backgroundColor: "color-mix(in srgb, var(--warn) 30%, transparent)" },
  ".cm-searchMatch-selected": { backgroundColor: "color-mix(in srgb, var(--warn) 60%, transparent)" },
  ".cm-panels": { borderBottom: "1px solid var(--border)", backgroundColor: "var(--hover)", color: "var(--fg)" },
  ".cm-panel.cm-search": { padding: "8px 40px 8px 12px", fontFamily: '"IBM Plex Sans", "Segoe UI", system-ui, sans-serif' },
  ".cm-panel.cm-search input, .cm-panel.cm-search button, .cm-panel.cm-search label": { margin: "2px 8px 2px 0", fontSize: "13px" },
  ".cm-panel.cm-search [name=close]": { top: "8px", right: "4px", color: "var(--fg2)", fontSize: "18px" },
  ".cm-textfield": { padding: "4px 8px", border: "1px solid var(--border)", borderRadius: "6px", backgroundColor: "var(--card)", color: "var(--fg)" },
  ".cm-button": { padding: "4px 10px", border: "1px solid var(--border)", borderRadius: "6px", background: "var(--card)", color: "var(--fg)" },
  ".cm-textfield:focus-visible, .cm-button:focus-visible": { outline: "2px solid var(--focus)", outlineOffset: "1px" },
});

/** One step of indentation as the file itself has it: a tab, or the least spaces a line begins with, two when none does. */
function stepOf(text: string): string {
  if (/^\t/m.test(text)) return "\t";
  const steps = (text.match(/^ {2,}(?=\S)/gm) ?? []).map(({ length }) => length);
  return " ".repeat(steps.reduce((least, length) => Math.min(least, length), steps[0] ?? 2));
}

/** `\n` alone breaks a line, as in the text the app reads and writes: any other break would be saved as a new line. */
const LINE_BREAKS: Extension = [
  EditorState.lineSeparator.of("\n"),
  EditorView.clipboardInputFilter.of((pasted) => pasted.replace(/\r\n?/g, "\n")),
];

/**
 * The source of a file to type in: numbered lines, undo, search (Ctrl+F), the file's colours, and a bar at the lines
 * changed since `saved`. `text` is the file's as it was last told by `onChange`; another text is shown by another `key`.
 * `marks` are ranges of it as in `SourceView`, `cards` gives the open cards of the problems so numbered, laid over the
 * editor under the line each one begins on. The editor starts at the first quote of `marks`.
 *
 * It lives in a shadow root: the release's content security policy refuses the styles the editor would put into the page.
 */
export function CodeEditor({
  ref,
  path,
  text,
  saved,
  marks,
  cards,
  plain = false,
  locked = false,
  pointer,
  onChange,
}: {
  ref?: Ref<EditorHandle>;
  path: string;
  text: string;
  saved: string;
  marks: Mark[];
  cards: (ids: number[]) => ReactNode;
  /** Without the file's colours: it is too large to parse at each key. */
  plain?: boolean;
  /** Takes no typing: another text is about to take the place of this one. */
  locked?: boolean;
  pointer?: PointerEvents;
  /** Hears the text once it is typed over, where its offsets stand now, and the `before` they were counted in. */
  onChange: (text: string, shift: Shift, before: string) => void;
}) {
  const host = useRef<HTMLDivElement>(null);
  const layer = useRef<HTMLDivElement>(null);
  const editor = useRef<EditorView>(null);
  const told = useRef(text);
  const lock = useRef(new Compartment());
  const latest = useRef({ onChange, pointer });
  latest.current = { onChange, pointer };
  const shown = useContext(ProblemsContext);

  /** Puts each line's cards right under it; the text between them moves as it is typed and wrapped. */
  function placeCards(view: EditorView) {
    const over = layer.current;
    if (over === null) return;
    const top = view.documentTop - over.getBoundingClientRect().top;
    const { rooms } = view.state.field(roomField);
    Array.from(over.children).forEach((card, index) => {
      if (rooms[index]) (card as HTMLElement).style.top = `${top + view.lineBlockAt(rooms[index].at).bottom}px`;
    });
  }

  useLayoutEffect(() => {
    const home = host.current!;
    const root = home.shadowRoot ?? home.attachShadow({ mode: "open" });
    const language = new Compartment();
    const quote = marks.find(({ problem }) => problem === undefined);
    const view = new EditorView({
      root,
      parent: root,
      scrollTo: quote && EditorView.scrollIntoView(quote.start, { y: "center" }),
      state: EditorState.create({
        doc: text,
        selection: { anchor: quote?.start ?? 0 },
        extensions: [
          LINE_BREAKS,
          lineNumbers(),
          history(),
          indentOnInput(),
          indentUnit.of(stepOf(text)),
          bracketMatching(),
          search({ top: true }),
          EditorView.lineWrapping,
          EditorState.phrases.of(PHRASES),
          EditorView.contentAttributes.of({ "aria-label": `Текст файла ${path}` }),
          keymap.of([...searchKeymap, ...historyKeymap, ...defaultKeymap, indentWithTab]),
          markField,
          roomField,
          changeField,
          language.of([]),
          lock.current.of(EditorState.readOnly.of(locked)),
          COLOURS,
          THEME,
          EditorView.updateListener.of((update) => {
            if (update.docChanged) {
              const before = told.current;
              told.current = update.state.doc.toString();
              latest.current.onChange(told.current, (offset, side) => update.changes.mapPos(offset, side), before);
            }
            if (update.docChanged || update.geometryChanged) {
              update.view.requestMeasure({ key: placeCards, read: () => null, write: (_, measured) => placeCards(measured) });
            }
          }),
        ],
      }),
    });
    editor.current = view;
    const tell = (name: keyof PointerEvents) => (event: Event) => latest.current.pointer?.[name](event);
    const listeners = [
      ["mouseover", tell("onMouseOver")],
      ["mouseout", tell("onMouseOut")],
      ["click", (event: Event) => view.state.selection.main.empty && tell("onClick")(event)],
    ] as const;
    listeners.forEach(([name, listener]) => root.addEventListener(name, listener));
    let live = true;
    if (!plain) {
      languageFor(path)
        .then((loaded) => live && loaded !== null && view.dispatch({ effects: language.reconfigure(loaded) }))
        .catch(() => {});
    }
    return () => {
      live = false;
      listeners.forEach(([name, listener]) => root.removeEventListener(name, listener));
      view.destroy();
      editor.current = null;
    };
  }, []);

  useLayoutEffect(() => {
    editor.current?.dispatch({ effects: setSaved.of(Text.of(saved.split("\n"))) });
  }, [saved]);

  useLayoutEffect(() => {
    editor.current?.dispatch({ effects: lock.current.reconfigure(EditorState.readOnly.of(locked)) });
  }, [locked]);

  /** Offsets of `text` fit the editor only while it holds that very text; what was typed since is told by the next render. */
  const holds = (view: EditorView | null) => view !== null && view.state.doc.length === text.length;

  useLayoutEffect(() => {
    if (holds(editor.current)) editor.current?.dispatch({ effects: setMarks.of(decorated(marks, shown)) });
  }, [marks, shown]);

  /** The open places from top to bottom, those that begin on one line together. */
  const lines = useMemo(() => {
    const found = new Map<number, { at: number; ids: number[] }>();
    for (const { problem, start } of [...marks].sort((one, other) => one.start - other.start)) {
      if (problem === undefined || !shown.open.has(problem)) continue;
      const line = text.lastIndexOf("\n", start - 1);
      const known = found.get(line);
      if (known === undefined) found.set(line, { at: start, ids: [problem] });
      else if (!known.ids.includes(problem)) known.ids.push(problem);
    }
    return [...found.values()];
  }, [marks, shown.open, text]);

  useLayoutEffect(() => {
    const view = editor.current;
    const over = layer.current;
    if (view === null || over === null) return;
    const lay = () => {
      if (!holds(view)) return;
      const rooms = lines.map(({ at }, index) => ({ at, height: (over.children[index] as HTMLElement).offsetHeight }));
      const kept = view.state.field(roomField).rooms;
      const same = kept.length === rooms.length && kept.every(({ at, height }, index) => at === rooms[index].at && height === rooms[index].height);
      if (!same) view.dispatch({ effects: setRooms.of(rooms) });
      placeCards(view);
    };
    lay();
    if (typeof ResizeObserver === "undefined" || lines.length === 0) return;
    const sizes = new ResizeObserver(lay);
    Array.from(over.children).forEach((card) => sizes.observe(card));
    return () => sizes.disconnect();
  });

  useImperativeHandle(
    ref,
    () => ({
      show: (offset) => {
        editor.current?.dispatch({ selection: { anchor: offset }, effects: EditorView.scrollIntoView(offset, { y: "center" }) });
      },
      insert: (offset, symbol) => {
        editor.current?.dispatch({
          changes: { from: offset, insert: symbol },
          selection: { anchor: offset + symbol.length },
          scrollIntoView: true,
          userEvent: "input",
        });
        editor.current?.focus();
      },
      text: () => editor.current?.state.doc.toString() ?? text,
      retype: (text) => {
        const state = editor.current?.state;
        if (state === undefined) return;
        const differing = diff(state.doc.toString(), text);
        const changes = state.changes(differing.map(({ fromA, toA, fromB, toB }) => ({ from: fromA, to: toA, insert: text.slice(fromB, toB) })));
        editor.current?.dispatch({ changes, selection: state.selection.map(changes, 1), annotations: isolateHistory.of("full") });
      },
      focus: () => editor.current?.focus(),
      topOf: (offset) => {
        const view = editor.current;
        return view === null ? 0 : view.documentTop + view.lineBlockAt(Math.min(offset, view.state.doc.length)).top;
      },
    }),
    [],
  );

  return (
    <div className="code-editor">
      <div ref={host} className="code-editor-host" />
      <div ref={layer} className="code-editor-cards">
        {lines.map(({ ids }) => (
          <div key={ids.join()} className="code-editor-card">
            {cards(ids)}
          </div>
        ))}
      </div>
    </div>
  );
}
