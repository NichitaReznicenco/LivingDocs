import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { undo } from "@codemirror/commands";
import { mockIPC } from "@tauri-apps/api/mocks";
import { describe, expect, it, vi } from "vitest";

import type { DocumentView, FileLink, FileProblem, FileProblems, FormatSettings, SaveOutcome } from "./api";
import { DocumentModal, DocumentTabsContext, Opened } from "./DocumentModal";
import { changedLines, editorIn, editorRoot, rooms, textIn, textOf, typeOver } from "./test-editor";

const ROOT = "D:\\cafe";
const CODE = "src/discount.ts";
const CODE_TEXT = "// Discount.\n\nconst REGULAR_AFTER = 3;\nconst DISCOUNT = 0.15;\nf(1);\n";
const CLIENT = "docs/client/features/F-002.md";
const CLIENT_TEXT = "# Скидка\n\nСкидка **10%** на весь заказ.\n";
const SECRET = 'const API_KEY = "abcd1234abcd1234abcd1234";';
const CUT = "[строка вырезана: похожа на секрет]";

const viewOf = (path: string, text: string, quote: string | null = null, extra: Partial<DocumentView> = {}): DocumentView => {
  const at = quote === null ? text.length : text.indexOf(quote);
  return { path, kind: "code", page: null, before: text.slice(0, at), marked: quote, after: text.slice(at + (quote?.length ?? 0)), ...extra };
};

const missing = (text: string, quote: string, symbol: string | null = ")"): FileProblem => {
  const from = text.indexOf(quote);
  return {
    source: "syntax",
    severity: symbol === null ? "warning" : "error",
    title: symbol === null ? "Ошибка синтаксиса" : `Ожидалось «${symbol}»`,
    text: "Этот символ нужен сразу после подчёркнутого.",
    spots: from < 0 ? [] : [{ page: null, line: text.slice(0, from).split("\n").length, from, to: from + quote.length }],
    sides: [],
    missing: symbol,
  };
};

type Asked = { path: string; page: number | null; text: string | null; links: FileLink[] };
type Saved = { path: string; text: string; base: string };

/**
 * Opens `view` as a file of the project that lies on disk as `disk` reads, one text for each reading, the last one from
 * then on. `problems` answers what is wrong in the text it is asked about, `save` how a save ends.
 */
async function open(
  view: DocumentView,
  {
    disk = [view.before + (view.marked ?? "") + view.after],
    problems = () => [],
    save = () => ({ state: "saved", sha256: "saved" }),
    readable = cutSecrets,
    settings = () => ({ options: {}, file: null, unread: null }),
    edited = [],
    cited = view.marked,
  }: {
    disk?: string[];
    problems?: (text: string) => FileProblem[] | Promise<FileProblem[]>;
    save?: (sent: Saved) => SaveOutcome | Promise<SaveOutcome>;
    readable?: (text: string) => string | Promise<string>;
    settings?: () => FormatSettings | Promise<FormatSettings>;
    edited?: string[];
    cited?: string | null;
  } = {},
) {
  const asked: Asked[] = [];
  const saves: Saved[] = [];
  let reads = 0;
  mockIPC(async (cmd, args): Promise<unknown> => {
    if (cmd === "document_source") {
      const read = Math.min(reads++, disk.length - 1);
      return { path: view.path, text: disk[read], sha256: `read-${read}` };
    }
    if (cmd === "file_problems") {
      const question = args as Asked;
      asked.push(question);
      const text = question.text ?? "";
      return { text, problems: await problems(text), notes: [] } satisfies FileProblems;
    }
    if (cmd === "save_document") {
      saves.push(args as Saved);
      return save(args as Saved);
    }
    if (cmd === "readable_text") return readable((args as { text: string }).text);
    if (cmd === "format_settings") return settings();
    throw new Error(`unexpected command ${cmd}`);
  });
  const onClose = vi.fn();
  const reread = vi.fn();
  const opened: Opened = { state: "shown", view, cited, root: ROOT };
  const shown = (edited: string[]) => (
    <DocumentTabsContext value={{ edited: new Set(edited), reread }}>
      <DocumentModal opened={opened} onClose={onClose} />
    </DocumentTabsContext>
  );
  const { rerender } = render(shown(edited));
  const dialog = screen.getByRole("dialog", { name: view.path });
  /** Tells the window which documents have edits in their tabs now. */
  const editTabs = (edited: string[]) => rerender(shown(edited));
  return { dialog, asked, saves, onClose, reread, editTabs };
}

/** A stand-in for the app's own cutting: every line with a key or a password. */
const cutSecrets = (text: string) => text.split("\n").map((line) => (/API_KEY|password/.test(line) ? CUT : line)).join("\n");

const editing = (dialog: HTMLElement) => waitFor(() => expect(editorRoot(dialog)).not.toBeNull());
const button = (within_: HTMLElement, name: string) => within(within_).getByRole("button", { name });
const question = () => screen.queryByRole("alertdialog");
const ctrlS = () => fireEvent.keyDown(document, { key: "s", code: "KeyS", ctrlKey: true });
const quoted = (dialog: HTMLElement) => textOf(dialog, "mark");
const underlined = (dialog: HTMLElement) => textOf(dialog, ".problem");
/** Clicks the first underlined place of the editor, as the pointer does. */
const clickPlace = (dialog: HTMLElement) => act(() => void fireEvent.click(editorRoot(dialog)!.querySelector(".problem")!));

describe("DocumentModal — typing in the source", () => {
  it("saves what is typed by Ctrl+S, the changed line marked until then", async () => {
    const { dialog, saves } = await open(viewOf(CODE, CODE_TEXT));
    await editing(dialog);
    expect(button(dialog, "Сохранить")).toBeDisabled();

    typeOver(dialog, "0.15", "0.10");

    expect(within(dialog).getByRole("status", { name: "Правки" })).toHaveTextContent("не сохранено");
    expect(changedLines(dialog)).toEqual(["4"]);

    ctrlS();

    await waitFor(() => expect(within(dialog).getByRole("status", { name: "Правки" })).toHaveTextContent("Сохранено"));
    expect(saves).toEqual([
      { root: ROOT, path: CODE, text: "// Discount.\n\nconst REGULAR_AFTER = 3;\nconst DISCOUNT = 0.10;\nf(1);\n", base: "read-0" },
    ]);
    expect(changedLines(dialog)).toEqual([]);
    expect(button(dialog, "Сохранить")).toBeDisabled();
  });

  it("saves by the button, over the file as the last save left it, and by a key of another layout", async () => {
    const { dialog, saves } = await open(viewOf(CODE, CODE_TEXT));
    await editing(dialog);

    typeOver(dialog, "0.15", "0.10");
    fireEvent.click(button(dialog, "Сохранить"));
    await waitFor(() => expect(button(dialog, "Сохранить")).toBeDisabled());
    typeOver(dialog, "0.10", "0.05");
    fireEvent.keyDown(document, { key: "ы", code: "KeyS", ctrlKey: true });

    await waitFor(() => expect(saves.map(({ base }) => base)).toEqual(["read-0", "saved"]));
  });

  it("saves nothing while nothing is typed, or once it is typed back", async () => {
    const { dialog, saves } = await open(viewOf(CODE, CODE_TEXT));
    await editing(dialog);

    ctrlS();
    typeOver(dialog, "0.15", "0.10");
    typeOver(dialog, "0.10", "0.15");
    ctrlS();

    expect(button(dialog, "Сохранить")).toBeDisabled();
    expect(saves).toEqual([]);
  });

  it("saves again what was typed and saved while the first save was going", async () => {
    const ends: ((outcome: SaveOutcome) => void)[] = [];
    const { dialog, saves } = await open(viewOf(CODE, CODE_TEXT), { save: () => new Promise((resolve) => ends.push(resolve)) });
    await editing(dialog);
    typeOver(dialog, "0.15", "0.10");
    ctrlS();
    await waitFor(() => expect(saves).toHaveLength(1));

    typeOver(dialog, "0.10", "0.05");
    ctrlS();
    await act(async () => ends[0]({ state: "saved", sha256: "first" }));

    await waitFor(() => expect(saves).toHaveLength(2));
    expect(saves[1].text).toContain("0.05");
    expect(saves[1].base).toBe("first");
    await act(async () => ends[1]({ state: "saved", sha256: "second" }));
    expect(button(dialog, "Сохранить")).toBeDisabled();
  });

  it("does not try again by itself when the save it waited for did not go through", async () => {
    const ends: ((outcome: SaveOutcome) => void)[] = [];
    const { dialog, saves } = await open(viewOf(CODE, CODE_TEXT), { save: () => new Promise((resolve) => ends.push(resolve)) });
    await editing(dialog);
    typeOver(dialog, "0.15", "0.10");
    ctrlS();
    await waitFor(() => expect(saves).toHaveLength(1));
    ctrlS();
    await act(async () => ends[0]({ state: "changed", sha256: "now" }));

    expect(await within(dialog).findByRole("alert")).toHaveTextContent("Файл изменился на диске");
    expect(saves).toHaveLength(1);
  });

  it("tells the tab of the same document to read it again once it is saved", async () => {
    const { dialog, reread } = await open(viewOf(CODE, CODE_TEXT));
    await editing(dialog);

    typeOver(dialog, "0.15", "0.10");
    ctrlS();

    await vi.waitFor(() => expect(reread).toHaveBeenCalledExactlyOnceWith(CODE));
  });

  it("keeps a lone carriage return of the file where it is", async () => {
    const text = "a = 1;\rb = 2;\nc = 3;\n";
    const { dialog, saves } = await open(viewOf(CODE, text));
    await editing(dialog);

    typeOver(dialog, "c = 3", "c = 4");
    ctrlS();

    await waitFor(() => expect(saves).toHaveLength(1));
    expect(saves[0].text).toBe("a = 1;\rb = 2;\nc = 4;\n");
  });

  it("shows a line like a secret as it is and saves it as it is", async () => {
    const real = `${SECRET}\nconst DISCOUNT = 0.15;\n`;
    const { dialog, saves } = await open(viewOf(CODE, `${CUT}\nconst DISCOUNT = 0.15;\n`), { disk: [real] });
    await editing(dialog);
    expect(textIn(dialog)).toBe(real);

    typeOver(dialog, "0.15", "0.10");
    ctrlS();

    await waitFor(() => expect(saves).toHaveLength(1));
    expect(saves[0].text).toBe(`${SECRET}\nconst DISCOUNT = 0.10;\n`);
  });
});

describe("DocumentModal — a file changed by someone else", () => {
  const conflict = (sent: Saved): SaveOutcome =>
    sent.base === "now" ? { state: "saved", sha256: "saved" } : { state: "changed", sha256: "now" };
  const theirs = CODE_TEXT.replace("0.15", "0.2");

  it("writes nothing over it and reads it again on request, the typed text let go", async () => {
    const { dialog, saves } = await open(viewOf(CODE, CODE_TEXT), { disk: [CODE_TEXT, theirs], save: conflict });
    await editing(dialog);
    typeOver(dialog, "0.15", "0.10");
    ctrlS();

    expect(await within(dialog).findByRole("alert")).toHaveTextContent("Файл изменился на диске");
    expect(textIn(dialog)).toContain("0.10");

    fireEvent.click(button(dialog, "Перечитать"));

    await waitFor(() => expect(textIn(dialog)).toBe(theirs));
    expect(within(dialog).queryByRole("alert")).toBeNull();
    expect(button(dialog, "Сохранить")).toBeDisabled();
    expect(saves).toHaveLength(1);
  });

  it("writes over it when told to save anyway", async () => {
    const { dialog, saves } = await open(viewOf(CODE, CODE_TEXT), { save: conflict });
    await editing(dialog);
    typeOver(dialog, "0.15", "0.10");
    ctrlS();

    fireEvent.click(await within(dialog).findByRole("button", { name: "Всё равно сохранить" }));

    await waitFor(() => expect(within(dialog).queryByRole("alert")).toBeNull());
    expect(saves.map(({ base }) => base)).toEqual(["read-0", "now"]);
    expect(button(dialog, "Сохранить")).toBeDisabled();
  });

  it("tells a file deleted since, or a save that failed, and keeps the typed text", async () => {
    const outcomes: (() => SaveOutcome | Promise<SaveOutcome>)[] = [
      () => ({ state: "missing" }),
      () => Promise.reject({ kind: "refused", message: "Документ src/discount.ts не записан: диск полон" }),
    ];
    const { dialog } = await open(viewOf(CODE, CODE_TEXT), { save: () => outcomes.shift()!() });
    await editing(dialog);
    typeOver(dialog, "0.15", "0.10");

    ctrlS();
    await waitFor(() => expect(within(dialog).getByRole("alert")).toHaveTextContent("Файл не найден"));
    ctrlS();
    await waitFor(() => expect(within(dialog).getByRole("alert")).toHaveTextContent("не записан: диск полон"));

    expect(textIn(dialog)).toContain("0.10");
    expect(button(dialog, "Сохранить")).toBeEnabled();
  });
});

describe("DocumentModal — closing with edits not saved", () => {
  it("closes at once when there are none", async () => {
    const { dialog, onClose } = await open(viewOf(CODE, CODE_TEXT));
    await editing(dialog);

    fireEvent.click(button(dialog, "Закрыть"));

    expect(question()).toBeNull();
    expect(onClose).toHaveBeenCalledOnce();
  });

  it("asks on the button, on Esc and on a click outside, and goes back to the text", async () => {
    const { dialog, onClose } = await open(viewOf(CODE, CODE_TEXT));
    await editing(dialog);
    typeOver(dialog, "0.15", "0.10");

    for (const close of [
      () => fireEvent.click(button(dialog, "Закрыть")),
      () => fireEvent.keyDown(document, { key: "Escape" }),
      () => fireEvent.mouseDown(dialog.parentElement!),
    ]) {
      close();
      expect(question()).toHaveTextContent("discount.ts");
      fireEvent.click(button(question()!, "Вернуться"));
      expect(question()).toBeNull();
      expect(editorRoot(dialog)!.activeElement).toHaveClass("cm-content");
    }
    fireEvent.keyDown(document, { key: "Escape" });
    expect(question()).not.toBeNull();
    fireEvent.keyDown(document, { key: "Escape" });
    expect(question()).toBeNull();

    expect(onClose).not.toHaveBeenCalled();
    expect(textIn(dialog)).toContain("0.10");
  });

  it("saves the very last key, though the window has not drawn it yet", async () => {
    const { dialog, saves } = await open(viewOf(CODE, CODE_TEXT));
    await editing(dialog);
    typeOver(dialog, "0.15", "0.1");

    editorIn(dialog).dispatch({ changes: { from: 0, insert: "/" } });
    ctrlS();

    await waitFor(() => expect(saves).toHaveLength(1));
    expect(saves[0].text).toBe("/// Discount.\n\nconst REGULAR_AFTER = 3;\nconst DISCOUNT = 0.1;\nf(1);\n");
  });

  it("asks about the very first key, though the window has not drawn it yet", async () => {
    const { dialog, onClose } = await open(viewOf(CODE, CODE_TEXT));
    await editing(dialog);

    editorIn(dialog).dispatch({ changes: { from: 0, insert: "/" } });
    fireEvent.keyDown(document, { key: "Escape" });

    expect(onClose).not.toHaveBeenCalled();
    expect(question()).not.toBeNull();
  });

  it("leaves Ctrl+S alone while it asks: the answer decides", async () => {
    const { dialog, saves } = await open(viewOf(CODE, CODE_TEXT));
    await editing(dialog);
    typeOver(dialog, "0.15", "0.10");
    fireEvent.click(button(dialog, "Закрыть"));

    ctrlS();

    expect(saves).toEqual([]);
    expect(question()).not.toBeNull();
  });

  it("closes without a save, or saves first", async () => {
    const without = await open(viewOf(CODE, CODE_TEXT));
    await editing(without.dialog);
    typeOver(without.dialog, "0.15", "0.10");
    fireEvent.click(button(without.dialog, "Закрыть"));

    fireEvent.click(button(question()!, "Не сохранять"));
    expect(without.onClose).toHaveBeenCalledOnce();
    expect(without.saves).toEqual([]);

    without.onClose.mockClear();
    fireEvent.click(button(without.dialog, "Закрыть"));
    fireEvent.click(button(question()!, "Сохранить"));
    await vi.waitFor(() => expect(without.onClose).toHaveBeenCalledOnce());
    expect(without.saves).toHaveLength(1);
  });

  it("stays open and says why when the save before closing does not go through", async () => {
    const { dialog, onClose } = await open(viewOf(CODE, CODE_TEXT), { save: () => ({ state: "changed", sha256: "now" }) });
    await editing(dialog);
    typeOver(dialog, "0.15", "0.10");
    fireEvent.click(button(dialog, "Закрыть"));

    fireEvent.click(button(question()!, "Сохранить"));

    expect(await within(dialog).findByRole("alert")).toHaveTextContent("Файл изменился на диске");
    expect(question()).toBeNull();
    expect(onClose).not.toHaveBeenCalled();
  });
});

describe("DocumentModal — problems of the typed text", () => {
  /** A stand-in for the parser: `f(` without its bracket misses it. */
  const bracket = (text: string) => (text.includes("f(1;") ? [missing(text, "f(1")] : []);

  it("underlines a mistake a moment after it is typed, before any save", async () => {
    const { dialog, asked, saves } = await open(viewOf(CODE, CODE_TEXT), { problems: bracket });
    await editing(dialog);
    await waitFor(() => expect(asked).toHaveLength(1));

    typeOver(dialog, "f(1)", "f(1");

    await waitFor(() => expect(underlined(dialog)).toBe("f(1"));
    expect(asked.map(({ text }) => text)).toEqual([CODE_TEXT, CODE_TEXT.replace("f(1)", "f(1")]);
    expect(saves).toEqual([]);
  });

  it("drops the answer about a text typed over since", async () => {
    const answers: ((problems: FileProblem[]) => void)[] = [];
    const { dialog, asked } = await open(viewOf(CODE, CODE_TEXT), {
      problems: () => new Promise<FileProblem[]>((resolve) => answers.push(resolve)),
    });
    await editing(dialog);
    typeOver(dialog, "f(1)", "f(1");
    await waitFor(() => expect(asked.length).toBeGreaterThan(1));
    const late = asked[asked.length - 1].text!;

    typeOver(dialog, "f(1", "f(1)");
    await act(async () => answers[answers.length - 1]([missing(late, "f(1")]));

    expect(underlined(dialog)).toBe("");
  });

  it("keeps an underline on its words while the text above it is typed", async () => {
    const broken = CODE_TEXT.replace("f(1)", "f(1");
    const { dialog } = await open(viewOf(CODE, broken), { problems: bracket });
    await waitFor(() => expect(underlined(dialog)).toBe("f(1"));

    typeOver(dialog, "// Discount.", "// The discount of regular guests.\n// Two lines.");

    expect(underlined(dialog)).toBe("f(1");
  });

  it("puts in the symbol the parser named, right after the underlined place", async () => {
    const broken = CODE_TEXT.replace("f(1)", "f(1");
    const { dialog } = await open(viewOf(CODE, broken), { problems: bracket });
    await waitFor(() => expect(underlined(dialog)).toBe("f(1"));
    clickPlace(dialog);

    fireEvent.click(await within(dialog).findByRole("button", { name: "Вставить )" }));

    expect(textIn(dialog)).toBe(CODE_TEXT);
    await waitFor(() => expect(underlined(dialog)).toBe(""));
    expect(within(dialog).queryByRole("group", { name: "Ожидалось «)»" })).toBeNull();
  });

  it("holds the symbol back after any edit, an undone one too, until the text is checked again", async () => {
    const broken = CODE_TEXT.replace("f(1)", "f(1");
    const { dialog, asked } = await open(viewOf(CODE, broken), { problems: bracket });
    await waitFor(() => expect(underlined(dialog)).toBe("f(1"));
    clickPlace(dialog);
    const insert = () => within(dialog).findByRole("button", { name: "Вставить )" });
    expect(await insert()).toBeEnabled();

    typeOver(dialog, "(1;", "");
    act(() => void undo(editorIn(dialog)));
    expect(textIn(dialog)).toBe(broken);
    expect(await insert()).toBeDisabled();

    await waitFor(() => expect(asked).toHaveLength(2));
    await waitFor(async () => expect(await insert()).toBeEnabled());
    fireEvent.click(await insert());
    expect(textIn(dialog)).toBe(CODE_TEXT);
  });

  it("offers nothing to put in when the parser named no symbol", async () => {
    const { dialog } = await open(viewOf(CODE, CODE_TEXT), { problems: (text) => [missing(text, "f(1", null)] });
    await waitFor(() => expect(underlined(dialog)).toBe("f(1"));

    clickPlace(dialog);

    const card = await within(dialog).findByRole("group", { name: "Ошибка синтаксиса" });
    expect(within(card).queryByRole("button", { name: /Вставить/ })).toBeNull();
  });

  it("keeps the card open while the text beside it is typed and checked again", async () => {
    const broken = CODE_TEXT.replace("f(1)", "f(1");
    const { dialog, asked } = await open(viewOf(CODE, broken), { problems: bracket });
    await waitFor(() => expect(underlined(dialog)).toBe("f(1"));
    clickPlace(dialog);
    const card = () => within(dialog).queryByRole("group", { name: "Ожидалось «)»" });
    expect(card()).not.toBeNull();

    typeOver(dialog, "// Discount.", "// Discounts.\n");
    expect(card()).not.toBeNull();
    await waitFor(() => expect(asked[asked.length - 1].text).toBe(textIn(dialog)));
    await act(() => new Promise((resolve) => setTimeout(resolve, 0)));

    expect(card()).not.toBeNull();
    const below = textIn(dialog).indexOf("f(1;\n") + "f(1;\n".length;
    expect(rooms(editorIn(dialog)).map(({ from, before }) => ({ from, before }))).toEqual([{ from: below, before: true }]);
  });

  it("tells a place rewritten since the analysis", async () => {
    const changed: FileProblem = {
      ...missing("", "", null),
      source: "analysis",
      title: "Место изменилось после сверки",
      text: "Было: «const DISCOUNT = 0.15». Запустите сверку заново.",
      spots: [],
    };
    const { dialog } = await open(viewOf(CODE, CODE_TEXT), { problems: (text) => (text.includes("0.15") ? [] : [changed]) });
    await editing(dialog);

    typeOver(dialog, "0.15", "0.10");

    await waitFor(() =>
      expect(within(dialog).getByRole("region", { name: "Проблемы" })).toHaveTextContent("Место изменилось после сверки"),
    );
  });
});

describe("DocumentModal — the quote a file is opened by", () => {
  it("is marked in the text to type in, and stays on its words after an edit above it", async () => {
    const { dialog } = await open(viewOf(CODE, CODE_TEXT, "const DISCOUNT = 0.15"));
    await editing(dialog);
    expect(quoted(dialog)).toBe("const DISCOUNT = 0.15");

    typeOver(dialog, "// Discount.", "// The discount of regular guests.\n");

    expect(quoted(dialog)).toBe("const DISCOUNT = 0.15");
  });

  it("is found past lines cut out as secrets and in a file of Windows line breaks", async () => {
    const shown = `${CUT}\r\nconst A = 1;\r\nconst B = 2;\r\nconst A = 1;\r\n`;
    const view = viewOf(CODE, shown);
    const from = shown.lastIndexOf("const A");
    const { dialog } = await open(
      { ...view, before: shown.slice(0, from), marked: "const A = 1;", after: "\r\n" },
      { disk: [`${SECRET}\nconst A = 1;\nconst B = 2;\nconst A = 1;\n`] },
    );
    await editing(dialog);

    expect(quoted(dialog)).toBe("const A = 1;");
    expect(editorRoot(dialog)!.querySelector("mark")!.closest(".cm-line")!.previousElementSibling).toHaveTextContent("const B = 2;");
  });
});

describe("DocumentModal — a Markdown file", () => {
  const look = (dialog: HTMLElement, name: string) => fireEvent.click(within(dialog).getByRole("radio", { name }));

  it("opens laid out; its source is typed in, laid out as typed and typed on where it was left", async () => {
    const { dialog, saves } = await open(viewOf(CLIENT, CLIENT_TEXT, null, { kind: "client" }));
    expect(within(dialog).getByRole("radio", { name: "Оформлено" })).toHaveAttribute("aria-checked", "true");
    expect(within(dialog).getByRole("heading", { name: "Скидка" })).toBeInTheDocument();
    expect(editorRoot(dialog)).toBeNull();

    look(dialog, "Исходник");
    await editing(dialog);
    typeOver(dialog, "# Скидка", "# Скидка гостям");
    look(dialog, "Оформлено");

    expect(await within(dialog).findByRole("heading", { name: "Скидка гостям" })).toBeInTheDocument();
    look(dialog, "Исходник");
    expect(textIn(dialog)).toContain("# Скидка гостям");
    ctrlS();
    await waitFor(() => expect(saves).toHaveLength(1));
  });

  it("keeps a line like a secret cut out where the file is only read, edits or none", async () => {
    const real = `# Доступ\n\n${SECRET}\n\nСкидка 10%.\n`;
    const { dialog } = await open(viewOf(CLIENT, real.replace(SECRET, CUT), "Скидка 10%", { kind: "client" }), { disk: [real] });
    expect(dialog).not.toHaveTextContent("abcd1234");

    look(dialog, "Исходник");
    await editing(dialog);
    typeOver(dialog, "# Доступ", "# Доступ гостя");
    look(dialog, "Оформлено");

    const text = dialog.querySelector(".modal-text--laid-out")!;
    expect(text).not.toHaveTextContent("abcd1234");
    await waitFor(() => expect(text).toHaveTextContent("Доступ гостя"));
    expect(text).toHaveTextContent(CUT);
    expect(text).not.toHaveTextContent("abcd1234");
    expect(text.querySelector("mark")).toHaveTextContent("Скидка 10%");
  });

  it("cuts out of the laid-out text what is a secret now, not what was one when it was opened", async () => {
    const real = `# Доступ\n\n${SECRET}\n\nСрок неделя.\n`;
    const { dialog } = await open(viewOf(CLIENT, real.replace(SECRET, CUT), null, { kind: "client" }), { disk: [real] });
    look(dialog, "Исходник");
    await editing(dialog);
    typeOver(dialog, "abcd1234abcd1234abcd1234", "abcd1234abcd1234abcd9999");
    typeOver(dialog, "Срок неделя.", "password: hunter2!");
    look(dialog, "Оформлено");

    const text = dialog.querySelector(".modal-text--laid-out")!;
    const secret = /abcd1234|hunter2/;
    expect(text).not.toHaveTextContent(secret);
    await waitFor(() => expect(text.textContent!.split(CUT)).toHaveLength(3));
    expect(text).not.toHaveTextContent(secret);
  });

  it("shows lines read again from disk as they are, and no new text until it is cut", async () => {
    const real = `# Доступ\n\n${SECRET}\n`;
    const theirs = "# Доступ\n\nСрок месяц.\n\npassword: hunter2!\n";
    const answers: (() => void)[] = [];
    const { dialog } = await open(viewOf(CLIENT, real.replace(SECRET, CUT), null, { kind: "client" }), {
      disk: [real, theirs],
      save: () => ({ state: "changed", sha256: "now" }),
      readable: (text) => new Promise((resolve) => answers.push(() => resolve(cutSecrets(text)))),
    });
    look(dialog, "Исходник");
    await editing(dialog);
    typeOver(dialog, "# Доступ", "# Доступ гостя");
    ctrlS();
    fireEvent.click(await within(dialog).findByRole("button", { name: "Перечитать" }));
    await waitFor(() => expect(textIn(dialog)).toBe(theirs));
    look(dialog, "Оформлено");

    const text = dialog.querySelector(".modal-text--laid-out")!;
    await waitFor(() => expect(answers.length).toBeGreaterThan(0));
    expect(text).not.toHaveTextContent("hunter2");
    await act(async () => answers.forEach((answer) => answer()));

    await waitFor(() => expect(text).toHaveTextContent("Срок месяц."));
    expect(text.textContent!.split(CUT)).toHaveLength(2);
    expect(text).not.toHaveTextContent("hunter2");
  });
});

describe("DocumentModal — problems of a Markdown file with a line like a secret", () => {
  it("are underlined in either look at their own words alone, though the secret is shown in one of them", async () => {
    const real = `# Доступ\n\n${SECRET}\n\nСкидка 10%.\n`;
    const { dialog, asked } = await open(viewOf(CLIENT, real.replace(SECRET, CUT), null, { kind: "client" }), {
      disk: [real],
      problems: (text) => [missing(text, "Скидка 10%", null)],
    });
    await waitFor(() => expect(dialog.querySelector(".modal-text--laid-out .problem")).toHaveTextContent("Скидка 10%"));

    fireEvent.click(within(dialog).getByRole("radio", { name: "Исходник" }));
    expect(underlined(dialog)).toBe("");

    await waitFor(() => expect(underlined(dialog)).toBe("Скидка 10%"));
    expect(asked.map(({ text }) => text)).toEqual([real.replace(SECRET, CUT), real]);
  });

  it("are not moved over a text they were not counted in", async () => {
    const real = "# Доступ\n\npassword: hunter2!\n\nСм. [план](plan.md)\n";
    const link = "[план](plan.md)";
    const dead = (text: string): FileProblem => ({ ...missing(text, link, null), source: "link", title: "Ссылка ведёт в никуда" });
    const { dialog } = await open(viewOf(CLIENT, real.replace("password: hunter2!", CUT), null, { kind: "client" }), {
      disk: [real],
      problems: (text) => (text.includes(link) ? [dead(text)] : []),
    });
    await waitFor(() => expect(dialog.querySelector(".modal-text--laid-out .problem")).not.toBeNull());
    fireEvent.click(within(dialog).getByRole("radio", { name: "Исходник" }));

    typeOver(dialog, "См.", "Смотрите");

    expect(underlined(dialog)).toBe("");
    await waitFor(() => expect(underlined(dialog)).toBe(link));
  });

  it("are looked for anew in a shorter text read from disk", async () => {
    const broken = CODE_TEXT.replace("f(1)", "f(1");
    const { dialog } = await open(viewOf(CODE, broken), {
      disk: [broken, "g(2);\n"],
      save: () => ({ state: "changed", sha256: "now" }),
      problems: (text) => (text.includes("f(1;") ? [missing(text, "f(1")] : []),
    });
    await waitFor(() => expect(underlined(dialog)).toBe("f(1"));
    typeOver(dialog, "// Discount.", "// Discounts.");
    ctrlS();
    fireEvent.click(await within(dialog).findByRole("button", { name: "Перечитать" }));
    await waitFor(() => expect(textIn(dialog)).toBe("g(2);\n"));

    typeOver(dialog, "g(2)", "g(3)");

    expect(textIn(dialog)).toBe("g(3);\n");
    expect(underlined(dialog)).toBe("");
    await waitFor(() => expect(within(dialog).getByRole("region", { name: "Проблемы" })).toHaveTextContent("Проблем не найдено"));
  });
});

describe("DocumentModal — a file only to be read", () => {
  it("says why the app does not write to it", async () => {
    mockIPC((cmd) => {
      if (cmd === "file_problems") return { text: "# Письмо\n", problems: [], notes: [] };
      throw { kind: "refused", message: "docs/client/originals/brief.md: оригиналы пока только читаются" };
    });
    render(
      <DocumentModal
        opened={{ state: "shown", view: viewOf("docs/client/originals/brief.md", "# Письмо\n", null, { kind: "client" }), cited: null, root: ROOT }}
        onClose={() => {}}
      />,
    );
    const dialog = screen.getByRole("dialog");
    await waitFor(() => expect(within(dialog).getByRole("region", { name: "Проблемы" })).toHaveTextContent("Проблем не найдено"));

    fireEvent.click(within(dialog).getByRole("radio", { name: "Исходник" }));

    expect(within(dialog).getByText("Только чтение: оригиналы пока только читаются")).toBeInTheDocument();
    expect(dialog.querySelector("[data-line='1']")).toHaveTextContent("# Письмо");
    expect(editorRoot(dialog)).toBeNull();
    expect(within(dialog).queryByRole("button", { name: "Сохранить" })).toBeNull();
  });

  it("is what a document edited in its tab is here, so the edits there are not saved over", async () => {
    const { dialog, saves } = await open(viewOf(CLIENT, CLIENT_TEXT, null, { kind: "client" }), { edited: [CLIENT] });
    fireEvent.click(within(dialog).getByRole("radio", { name: "Исходник" }));

    expect(await within(dialog).findByText(/^Только чтение: .*открыт.*вкладк/)).toBeInTheDocument();
    ctrlS();

    expect(editorRoot(dialog)).toBeNull();
    expect(within(dialog).queryByRole("button", { name: "Сохранить" })).toBeNull();
    expect(saves).toEqual([]);
  });

  it("is what a report is, without a word about it: the app writes reports itself", () => {
    mockIPC((cmd) => {
      throw new Error(`unexpected command ${cmd}`);
    });
    render(<DocumentModal opened={{ state: "shown", view: viewOf("docs/mismatches/a.md", "# Отчёт", null, { kind: "report" }), cited: null }} onClose={() => {}} />);
    const dialog = screen.getByRole("dialog");
    fireEvent.click(within(dialog).getByRole("radio", { name: "Исходник" }));

    expect(editorRoot(dialog)).toBeNull();
    expect(dialog).not.toHaveTextContent("Только чтение");
    expect(within(dialog).queryByRole("button", { name: "Сохранить" })).toBeNull();
  });
});

describe("DocumentModal — a document whose tab gets edits while the window has its own", () => {
  it("keeps what is typed here, says why it cannot be saved, and lets it be saved once the tab has none", async () => {
    const { dialog, saves, editTabs } = await open(viewOf(CLIENT, CLIENT_TEXT, null, { kind: "client" }));
    fireEvent.click(within(dialog).getByRole("radio", { name: "Исходник" }));
    await editing(dialog);
    typeOver(dialog, "10%", "12%");

    editTabs([CLIENT]);

    expect(textIn(dialog)).toContain("12%");
    expect(within(dialog).getByText(/открыт с несохранёнными правками во вкладке/)).toBeInTheDocument();
    expect(button(dialog, "Сохранить")).toBeDisabled();
    ctrlS();
    expect(saves).toEqual([]);

    editTabs([]);
    expect(textIn(dialog)).toContain("12%");
    ctrlS();
    await waitFor(() => expect(saves).toHaveLength(1));
  });

  it("turns to reading only when the window has nothing typed", async () => {
    const { dialog, editTabs } = await open(viewOf(CLIENT, CLIENT_TEXT, null, { kind: "client" }));
    fireEvent.click(within(dialog).getByRole("radio", { name: "Исходник" }));
    await editing(dialog);

    editTabs([CLIENT]);
    expect(editorRoot(dialog)).toBeNull();
    expect(within(dialog).getByText(/^Только чтение: .*вкладке/)).toBeInTheDocument();

    editTabs([]);
    await editing(dialog);
  });
});

describe("DocumentModal — the keyboard stays inside", () => {
  it("goes round the window by Tab and Shift+Tab, the text to type in among its controls", async () => {
    const broken = CODE_TEXT.replace("f(1)", "f(1");
    const outside = document.body.appendChild(document.createElement("button"));
    const { dialog } = await open(viewOf(CODE, broken), { problems: (text) => [missing(text, "f(1")] });
    await waitFor(() => expect(underlined(dialog)).toBe("f(1"));
    const first = within(dialog).getByRole("button", { name: /^Проблемы: 1/ });
    const last = within(within(dialog).getByRole("region", { name: "Проблемы" })).getAllByRole("button").pop()!;

    first.focus();
    expect(fireEvent.keyDown(first, { key: "Tab", shiftKey: true })).toBe(false);
    expect(last).toHaveFocus();
    expect(fireEvent.keyDown(last, { key: "Tab" })).toBe(false);
    expect(first).toHaveFocus();
    outside.focus();
    fireEvent.keyDown(outside, { key: "Tab" });
    expect(first).toHaveFocus();
    outside.remove();
  });

  it("goes round through the text when it is the last control", async () => {
    const { dialog } = await open(viewOf(CODE, CODE_TEXT));
    await editing(dialog);
    const first = button(dialog, "Оформить");

    first.focus();
    fireEvent.keyDown(first, { key: "Tab", shiftKey: true });

    expect(editorRoot(dialog)!.activeElement).toHaveClass("cm-content");
  });

  it("stays in the question while it is asked", async () => {
    const { dialog } = await open(viewOf(CODE, CODE_TEXT));
    await editing(dialog);
    typeOver(dialog, "0.15", "0.10");
    fireEvent.click(button(dialog, "Закрыть"));
    const answers = within(question()!).getAllByRole("button");

    expect(answers[0]).toHaveFocus();
    fireEvent.keyDown(answers[0], { key: "Tab", shiftKey: true });
    expect(answers[answers.length - 1]).toHaveFocus();
    fireEvent.keyDown(answers[answers.length - 1], { key: "Tab" });
    expect(answers[0]).toHaveFocus();
  });
});

describe("DocumentModal — another file shown in the same window", () => {
  it("never writes the text of one file under the name of the other", async () => {
    const texts: Record<string, string> = { [CODE]: CODE_TEXT, "src/tips.ts": "const TIPS = 5;\n" };
    const saves: Saved[] = [];
    mockIPC((cmd, args): unknown => {
      const { path } = args as { path: string };
      if (cmd === "document_source") return { path, text: texts[path], sha256: `of ${path}` };
      if (cmd === "file_problems") return { text: (args as Asked).text, problems: [], notes: [] };
      saves.push(args as Saved);
      return { state: "saved", sha256: "saved" };
    });
    const window_ = (opened: Opened) => <DocumentModal opened={opened} onClose={() => {}} />;
    const shown = (path: string): Opened => ({ state: "shown", view: viewOf(path, texts[path]), cited: null, root: ROOT });
    const { rerender } = render(window_(shown(CODE)));
    await editing(screen.getByRole("dialog"));
    typeOver(screen.getByRole("dialog"), "0.15", "0.10");

    rerender(window_({ state: "loading", title: "src/tips.ts", cited: null }));
    rerender(window_(shown("src/tips.ts")));
    ctrlS();
    const dialog = screen.getByRole("dialog", { name: "src/tips.ts" });
    await waitFor(() => expect(textIn(dialog)).toBe("const TIPS = 5;\n"));
    ctrlS();
    expect(saves).toEqual([]);

    typeOver(dialog, "5", "10");
    ctrlS();
    await waitFor(() => expect(saves).toEqual([{ root: ROOT, path: "src/tips.ts", text: "const TIPS = 10;\n", base: "of src/tips.ts" }]));
  });
});

describe("DocumentModal — «Оформить»", () => {
  const format = (dialog: HTMLElement) => button(dialog, "Оформить");
  const told = (dialog: HTMLElement) => within(dialog).queryByRole("status", { name: "Оформление" });
  const opened = async (path: string, text: string, options: Parameters<typeof open>[1] = {}) => {
    const shown = await open(viewOf(path, text), options);
    if (/\.md$/.test(path)) fireEvent.click(within(shown.dialog).getByRole("radio", { name: "Исходник" }));
    await editing(shown.dialog);
    return shown;
  };
  const LONG = { timeout: 15_000 };

  it.each([
    ["src/a.ts", "const  a:number = 1\nif(a){f( a )}\n", "const a: number = 1;\nif (a) {\n  f(a);\n}\n"],
    ["src/a.tsx", "const a = <b  >{1}</b>\n", "const a = <b>{1}</b>;\n"],
    ["src/a.js", "let a = {b:1,c:'d'}\n", 'let a = { b: 1, c: "d" };\n'],
    ["src/a.json", '{"a":1,\n   "b":[1,2]}\n', '{ "a": 1, "b": [1, 2] }\n'],
    ["src/a.css", "a{color:red;margin:0 }\n", "a {\n  color: red;\n  margin: 0;\n}\n"],
    ["docs/a.md", "| ID | Требование |\n|--|--|\n| 1 | Скидка гостю |\n", "| ID  | Требование   |\n| --- | ------------ |\n| 1   | Скидка гостю |\n"],
    [
      "src/a.vue",
      "<template><p>{{ a  }}</p></template>\n<script setup lang=\"ts\">\nconst  a = 1\n</script>\n<style>\na{color:red}\n</style>\n",
      "<template>\n  <p>{{ a }}</p>\n</template>\n<script setup lang=\"ts\">\nconst a = 1;\n</script>\n<style>\na {\n  color: red;\n}\n</style>\n",
    ],
  ])("aligns %s and saves nothing by itself", async (path, text, aligned) => {
    const { dialog, saves } = await opened(path, text);

    fireEvent.click(format(dialog));

    await waitFor(() => expect(textIn(dialog)).toBe(aligned), LONG);
    expect(told(dialog)).toHaveTextContent("Оформлено");
    expect(within(dialog).getByRole("status", { name: "Правки" })).toHaveTextContent("не сохранено");
    expect(saves).toEqual([]);
  }, 20_000);

  it("is undone at once, what was typed before it left as it was typed", async () => {
    const { dialog } = await opened(CODE, "const a={b:1}\nconst c={d:2}\n");
    act(() => editorIn(dialog).dispatch({ changes: { from: 0, insert: "// x\n" }, userEvent: "input.type" }));
    const typed = textIn(dialog);

    fireEvent.click(format(dialog));
    await waitFor(() => expect(textIn(dialog)).toBe("// x\nconst a = { b: 1 };\nconst c = { d: 2 };\n"), LONG);

    act(() => void undo(editorIn(dialog)));
    expect(textIn(dialog)).toBe(typed);
    act(() => void undo(editorIn(dialog)));
    expect(textIn(dialog)).toBe("const a={b:1}\nconst c={d:2}\n");
  }, 20_000);

  it("leaves the cursor, the quote and the problems on their words", async () => {
    const text = "const a={b:1}\nconst DISCOUNT=0.15\nf( DISCOUNT )\n";
    const { dialog } = await open(viewOf(CODE, text, "DISCOUNT=0.15"), {
      problems: (text) => (text.includes("f( DISCOUNT") ? [missing(text, "f( DISCOUNT", null)] : []),
    });
    await waitFor(() => expect(underlined(dialog)).toBe("f( DISCOUNT"));
    const view = editorIn(dialog);
    act(() => view.dispatch({ selection: { anchor: text.indexOf("0.15") } }));

    fireEvent.click(format(dialog));

    await waitFor(() => expect(textIn(dialog)).toBe("const a = { b: 1 };\nconst DISCOUNT = 0.15;\nf(DISCOUNT);\n"), LONG);
    expect(quoted(dialog)).toBe("DISCOUNT = 0.15");
    expect(underlined(dialog)).toBe("f(DISCOUNT");
    expect(view.state.sliceDoc(view.state.selection.main.head)).toMatch(/^0\.15;/);
  }, 20_000);

  it("is started by Shift+Alt+F in any layout, and says when there is nothing to align", async () => {
    const { dialog } = await opened(CODE, "const a = 1;\n");

    fireEvent.keyDown(document, { key: "А", code: "KeyF", altKey: true, shiftKey: true });

    await waitFor(() => expect(told(dialog)).toHaveTextContent("Уже оформлено"), LONG);
    expect(button(dialog, "Сохранить")).toBeDisabled();
    typeOver(dialog, "1", "2");
    expect(told(dialog)).toBeEmptyDOMElement();
  }, 20_000);

  it.each([
    ["src/a.ts", "const a = 1\n\nf(1;\n", 3, ";\n"],
    ["src/a.css", "a { color: red; }\nb { color: red; } }\n", 2, "}\n"],
    ["src/a.json", '{\n  "a": 1,,\n}\n', 2, ","],
    ["src/a.vue", "<template><p>{{ a }}</p></template>\n<script setup lang=\"ts\">\nconst a = f(1;\nlet  b=2\n</script>\n", 3, ";\nlet"],
    ["src/b.vue", "<template>\n<p>{{ a }}</p>\n</template>\n<style>\na{color:red;} }\n</style>\n", 5, "}\n</style>"],
  ])("touches nothing in %s with a mistake, and says where it is", async (path, text, line, at) => {
    const { dialog } = await opened(path, text);

    fireEvent.click(format(dialog));

    await waitFor(() => expect(told(dialog)).toHaveTextContent(`Оформить не вышло: ошибка в строке ${line}, текст не изменён`), LONG);
    expect(textIn(dialog)).toBe(text);
    const { state } = editorIn(dialog);
    expect(state.doc.lineAt(state.selection.main.head).number).toBe(line);
    expect(state.sliceDoc(state.selection.main.head)).toMatch(new RegExp(`^${at}`));
  }, 20_000);

  it("touches nothing in a Vue file with a mistake inside its template either", async () => {
    const text = "<script>\nlet  a=1\n</script>\n<template>\n<p>{{ a + }}</p>\n</template>\n";
    const { dialog } = await opened("src/a.vue", text);

    fireEvent.click(format(dialog));

    await waitFor(() => expect(told(dialog)).toHaveTextContent("Оформить не вышло: ошибка в строке 5, текст не изменён"), LONG);
    expect(textIn(dialog)).toBe(text);
  }, 20_000);

  it.each([
    ["src/main.rs", "fn main() {}\n", /^Оформить нельзя: .*Markdown, TypeScript, JavaScript, JSON, CSS и Vue/],
    ["src/big.ts", "let a=1\n".repeat(5_001), /^Оформить нельзя: файл слишком большой/],
  ])("stays within reach of the keyboard and tells why %s is not aligned", async (path, text, reason) => {
    const { dialog } = await opened(path, text);
    expect(format(dialog)).toHaveAttribute("aria-disabled", "true");
    expect(format(dialog)).toBeEnabled();
    expect(format(dialog).title).toMatch(reason);

    fireEvent.click(format(dialog));

    expect(told(dialog)).toHaveTextContent(reason);
    expect(textIn(dialog)).toBe(text);
  });

  it("aligns as the project's settings say, line breaks and programs of theirs left out", async () => {
    const options = { singleQuote: true, tabWidth: 4, semi: false, endOfLine: "crlf", parser: "babel", plugins: ["prettier-plugin-x"] };
    const { dialog } = await opened("src/a.ts", 'if(a){f("b" as string)}\n', { settings: () => ({ options, file: "package.json", unread: null }) });

    fireEvent.click(format(dialog));

    await waitFor(() => expect(textIn(dialog)).toBe("if (a) {\n    f('b' as string)\n}\n"), LONG);
  }, 20_000);

  it("says which settings of the project it did not read, and which did not fit", async () => {
    const answers: FormatSettings[] = [
      { options: {}, file: null, unread: "prettier.config.js" },
      { options: { tabWidth: "много" }, file: "web/.prettierrc", unread: null },
    ];
    const { dialog } = await opened(CODE, "const a=1\n", { settings: () => answers.shift()! });

    fireEvent.click(format(dialog));
    await waitFor(() => expect(told(dialog)).toHaveTextContent("Оформлено без настроек проекта: prettier.config.js приложение не читает"), LONG);
    typeOver(dialog, "1", " 2");
    fireEvent.click(format(dialog));

    await waitFor(() => expect(told(dialog)).toHaveTextContent(/^Оформить не вышло: настройки web\/\.prettierrc не подходят .*tabWidth/), LONG);
    expect(textIn(dialog)).toBe("const a =  2;\n");
  }, 20_000);

  it("does not put an aligned old text over what was typed meanwhile", async () => {
    let answer: (settings: FormatSettings) => void = () => {};
    const { dialog } = await opened(CODE, "const a=1\n", { settings: () => new Promise((resolve) => (answer = resolve)) });
    fireEvent.click(format(dialog));
    typeOver(dialog, "a=1", "a=12");
    await act(async () => answer({ options: {}, file: null, unread: null }));

    await waitFor(() => expect(told(dialog)).toHaveTextContent("Текст изменился, пока оформлялся"), LONG);
    expect(textIn(dialog)).toBe("const a=12\n");
  }, 20_000);

  it("aligns the very last key too, though the window has not drawn it yet", async () => {
    const { dialog } = await opened(CODE, "const a=1\n");

    editorIn(dialog).dispatch({ changes: { from: "const a=1".length, insert: "2" } });
    fireEvent.click(format(dialog));

    await waitFor(() => expect(told(dialog)).toHaveTextContent(/^(Оформлено|Текст)/), LONG);
    expect(textIn(dialog)).toBe("const a = 12;\n");
  }, 20_000);

  it("is offered only where the file is typed in", async () => {
    const { dialog } = await open(viewOf(CLIENT, "#  Скидка\n", null, { kind: "client" }));
    await waitFor(() => expect(within(dialog).queryByRole("button", { name: "Сохранить" })).not.toBeNull());

    expect(within(dialog).queryByRole("button", { name: "Оформить" })).toBeNull();
    fireEvent.click(within(dialog).getByRole("radio", { name: "Исходник" }));
    expect(format(dialog)).toBeInTheDocument();
  });
});

describe("DocumentModal — a very large file", () => {
  it("is typed in and saved without colours, and says so", async () => {
    const line = 'const name = "guest";\n';
    const small = await open(viewOf(CODE, line));
    await waitFor(() => expect(editorRoot(small.dialog)?.querySelector(".cm-line span[class]")).toBeTruthy(), { timeout: 10_000 });
    expect(small.dialog).not.toHaveTextContent("слишком большой");
    cleanup();

    const big = await open(viewOf("src/big.ts", line.repeat(5_001)));
    await editing(big.dialog);
    await act(() => new Promise((resolve) => setTimeout(resolve, 200)));

    expect(editorRoot(big.dialog)!.querySelector(".cm-line span[class]")).toBeNull();
    expect(big.dialog).toHaveTextContent("Файл слишком большой: правится без подсветки и проверки синтаксиса");
    act(() => editorIn(big.dialog).dispatch({ changes: { from: 0, insert: "// New.\n" } }));
    ctrlS();
    await waitFor(() => expect(big.saves).toHaveLength(1));
  });
});
