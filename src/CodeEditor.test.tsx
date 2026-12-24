import { act, render, waitFor } from "@testing-library/react";
import { undo } from "@codemirror/commands";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { CodeEditor } from "./CodeEditor";
import { Mark, ProblemsContext } from "./marks";
import { changedLines, editorIn, editorRoot, rooms } from "./test-editor";

const TEXT = "const a = 1;\nconst b = 2;\nconst c = 3;\nconst d = 4;";
const at = (quote: string): Mark => ({ start: TEXT.indexOf(quote), end: TEXT.indexOf(quote) + quote.length, problem: 0 });

const CARD_HEIGHT = 120;

/** The editor over `TEXT` with the card of the problem at `mark` open. */
function open(mark: Mark) {
  const looks = [{ title: "Ожидалось «;»", error: true }];
  const { container } = render(
    <ProblemsContext value={{ looks, open: new Set([0]), at: null, kin: new Set() }}>
      <CodeEditor
        path="src/a.ts"
        text={TEXT}
        saved={TEXT}
        marks={[mark]}
        cards={(ids) => ids.map((id) => <div key={id}>карточка {id}</div>)}
        onChange={() => {}}
      />
    </ProblemsContext>,
  );
  return { container, view: editorIn(container) };
}

describe("CodeEditor", () => {
  const measured = Object.getOwnPropertyDescriptor(HTMLElement.prototype, "offsetHeight")!;
  beforeEach(() => {
    Object.defineProperty(HTMLElement.prototype, "offsetHeight", {
      configurable: true,
      get(this: HTMLElement) {
        return this.classList.contains("code-editor-card") ? CARD_HEIGHT : 0;
      },
    });
  });
  afterEach(() => Object.defineProperty(HTMLElement.prototype, "offsetHeight", measured));

  it("keeps room for an open card before the start of the next line, never after the end of its own", () => {
    const { container, view } = open(at("b = 2"));

    expect(container).toHaveTextContent("карточка 0");
    expect(rooms(view)).toEqual([{ from: TEXT.indexOf("const c"), before: true, height: CARD_HEIGHT }]);

    act(() => view.dispatch({ changes: { from: 0, insert: "// Four.\n" } }));

    expect(rooms(view)).toEqual([{ from: view.state.doc.toString().indexOf("const c"), before: true, height: CARD_HEIGHT }]);
  });

  it("keeps no room under the last line: its card floats below the text", () => {
    const { container, view } = open(at("d = 4"));

    expect(container).toHaveTextContent("карточка 0");
    expect(rooms(view)).toEqual([]);
  });

  it("marks the lines changed since the file was saved, and unmarks them once they are as they were", () => {
    const { container, view } = open(at("b = 2"));
    expect(changedLines(container)).toEqual([]);

    act(() => view.dispatch({ changes: { from: TEXT.indexOf("3"), to: TEXT.indexOf("3") + 1, insert: "30" }, userEvent: "input.type" }));
    expect(changedLines(container)).toEqual(["3"]);

    act(() => void undo(view));
    expect(changedLines(container)).toEqual([]);
  });

  it("colours every kind of file the project's packages take, and leaves an unknown one plain", async () => {
    const samples: [string, string][] = [
      ["rs", "fn a() -> u32 { 1 }"],
      ["ts", "const a: number = 1;"],
      ["tsx", "const a = <b>1</b>;"],
      ["js", "const a = 1;"],
      ["jsx", "const a = <b>1</b>;"],
      ["py", "def a(): return 1"],
      ["cs", "class A { int B = 1; }"],
      ["java", "class A { int b = 1; }"],
      ["go", "func a() int { return 1 }"],
      ["kt", "fun a(): Int = 1"],
      ["vue", "<script>const a = 1;</script>"],
      ["svelte", "<script>const a = 1;</script>"],
      ["css", "a { color: red; }"],
      ["toml", "a = 1"],
      ["json", '{ "a": 1 }'],
      ["md", "# Заголовок"],
      ["xyz", "const a = 1;"],
    ];
    const coloured: string[] = [];
    for (const [extension, text] of samples) {
      const { container, unmount } = render(
        <CodeEditor path={`src/a.${extension}`} text={text} saved={text} marks={[]} cards={() => null} onChange={() => {}} />,
      );
      const colours = () => editorRoot(container)!.querySelectorAll(".cm-line span[class]").length;
      await waitFor(() => expect(colours()).toBeGreaterThan(0), { timeout: extension === "xyz" ? 200 : 5000 }).then(
        () => coloured.push(extension),
        () => {},
      );
      unmount();
    }

    expect(coloured).toEqual(samples.map(([extension]) => extension).filter((extension) => extension !== "xyz"));
  }, 30_000);

  it("is styled inside a root of its own, for the release refuses styles put into the page", () => {
    const styles = document.head.querySelectorAll("style").length;
    const { container } = open(at("b = 2"));

    expect(editorRoot(container)).toBeInstanceOf(ShadowRoot);
    expect(document.head.querySelectorAll("style")).toHaveLength(styles);
  });
});
