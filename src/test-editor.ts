import { act } from "@testing-library/react";
import { EditorView } from "@codemirror/view";

/** The root the editor in `within` lives in, or null when there is no editor. */
export function editorRoot(within: Element): ShadowRoot | null {
  return within.querySelector(".code-editor-host")?.shadowRoot ?? null;
}

/** The editor shown in `within`, to type in: jsdom has no layout, so the text is typed through the editor itself. */
export function editorIn(within: Element): EditorView {
  const dom = editorRoot(within)?.querySelector<HTMLElement>(".cm-editor") ?? null;
  const view = dom === null ? null : EditorView.findFromDOM(dom);
  if (view === null) throw new Error("no editor is shown");
  return view;
}

export const textIn = (within: Element) => editorIn(within).state.doc.toString();

/** Types `text` in the place of `quote`, as a person does after selecting it. */
export function typeOver(within: Element, quote: string, text: string) {
  const view = editorIn(within);
  const from = view.state.doc.toString().indexOf(quote);
  if (from < 0) throw new Error(`no «${quote}» in the editor`);
  act(() => view.dispatch({ changes: { from, to: from + quote.length, insert: text }, userEvent: "input.type" }));
}

/** The text of every element of the editor `selector` finds, joined: a mark across lines is cut at them. */
export const textOf = (within: Element, selector: string) =>
  Array.from(editorRoot(within)?.querySelectorAll(selector) ?? [], (piece) => piece.textContent).join("");

/** The numbers of the lines marked as changed. */
export const changedLines = (within: Element) =>
  Array.from(editorRoot(within)?.querySelectorAll(".cm-gutterElement.is-changed") ?? [], (line) => line.textContent);

/** The room kept in the text for open cards: where it stands, and whether it belongs before that place. */
export function rooms(view: EditorView): { from: number; before: boolean; height: number }[] {
  const found: { from: number; before: boolean; height: number }[] = [];
  for (const set of view.state.facet(EditorView.decorations)) {
    if (typeof set === "function") continue;
    set.between(0, view.state.doc.length, (from, _to, { spec, startSide }) => {
      if (spec.block === true) found.push({ from, before: startSide < 0, height: spec.widget.estimatedHeight });
    });
  }
  return found;
}
