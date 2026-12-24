import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { mockIPC } from "@tauri-apps/api/mocks";
import { describe, expect, it } from "vitest";

import type { DocumentView, SaveOutcome } from "./api";
import { useFileWindow } from "./fileWindow";
import { editorRoot, textIn, typeOver } from "./test-editor";

const ROOT = "D:\\cafe";
const TEXTS: Record<string, string> = { "src/discount.ts": "const DISCOUNT = 0.15;\n", "src/tips.ts": "const TIPS = 5;\n" };
type Saved = { path: string; text: string; base: string };

const viewOf = (path: string): DocumentView => ({ path, kind: "code", page: null, before: TEXTS[path], marked: null, after: "" });

/** A list of files that open in the window, one of which cannot be. */
function Files() {
  const { open, fileWindow } = useFileWindow();
  const read = (path: string) => (path in TEXTS ? Promise.resolve(viewOf(path)) : Promise.reject({ message: "Файл не входит в блокнот" }));
  return (
    <div data-testid="pane">
      {[...Object.keys(TEXTS), "src/gone.ts"].map((path) => (
        <button key={path} type="button" onClick={() => open({ title: path, cited: null, root: ROOT, read: () => read(path) })}>
          {path}
        </button>
      ))}
      {fileWindow}
    </div>
  );
}

async function openEdited(save: () => SaveOutcome = () => ({ state: "saved", sha256: "saved" })) {
  const saves: Saved[] = [];
  mockIPC((cmd, args): unknown => {
    const { path, text } = args as Saved;
    if (cmd === "document_source") return { path, text: TEXTS[path], sha256: `of ${path}` };
    if (cmd === "file_problems") return { text, problems: [], notes: [] };
    if (cmd !== "save_document") throw new Error(`unexpected command ${cmd}`);
    saves.push({ path, text, base: (args as Saved).base });
    return save();
  });
  render(<Files />);
  choose("src/discount.ts");
  await shown("src/discount.ts");
  typeOver(screen.getByRole("dialog"), "0.15", "0.10");
  return saves;
}

/** Chooses a file in the list, which the window covers but the keyboard could once reach. */
const choose = (path: string) => fireEvent.click(screen.getByRole("button", { name: path }));
const shown = async (path: string) => {
  const dialog = await screen.findByRole("dialog", { name: path });
  await waitFor(() => expect(editorRoot(dialog)).not.toBeNull());
  return dialog;
};
const question = () => screen.queryByRole("alertdialog");
const answer = (name: string) => fireEvent.click(within(question()!).getByRole("button", { name }));

describe("useFileWindow", () => {
  it("asks before another file takes the place of one with edits not saved, and goes back to it", async () => {
    const saves = await openEdited();

    choose("src/tips.ts");

    expect(question()).toHaveTextContent("discount.ts");
    answer("Вернуться");
    expect(textIn(screen.getByRole("dialog", { name: "src/discount.ts" }))).toBe("const DISCOUNT = 0.10;\n");
    expect(saves).toEqual([]);
  });

  it("opens the other file once the edits are let go, or saved under their own name", async () => {
    const saves = await openEdited();
    choose("src/tips.ts");
    answer("Не сохранять");
    expect(textIn(await shown("src/tips.ts"))).toBe("const TIPS = 5;\n");
    expect(saves).toEqual([]);

    typeOver(screen.getByRole("dialog"), "5", "10");
    choose("src/discount.ts");
    answer("Сохранить");
    expect(textIn(await shown("src/discount.ts"))).toBe("const DISCOUNT = 0.15;\n");
    expect(saves).toEqual([{ path: "src/tips.ts", text: "const TIPS = 10;\n", base: "of src/tips.ts" }]);
    expect(screen.getAllByRole("dialog")).toHaveLength(1);
  });

  it("stays at the file whose edits could not be saved", async () => {
    await openEdited(() => ({ state: "changed", sha256: "now" }));
    choose("src/tips.ts");
    answer("Сохранить");

    expect(await screen.findByRole("alert")).toHaveTextContent("Файл изменился на диске");
    expect(textIn(screen.getByRole("dialog", { name: "src/discount.ts" }))).toBe("const DISCOUNT = 0.10;\n");
    expect(question()).toBeNull();
  });

  it("closes a file that could not be opened over another one", async () => {
    await openEdited();
    choose("src/gone.ts");
    answer("Не сохранять");
    expect(await screen.findByRole("alert")).toHaveTextContent("Файл не входит в блокнот");

    fireEvent.click(screen.getByRole("button", { name: "Закрыть" }));

    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("stands outside the panel it is opened from, which may be hidden at any time", async () => {
    await openEdited();

    expect(screen.getByTestId("pane")).not.toContainElement(screen.getByRole("dialog"));
  });
});
