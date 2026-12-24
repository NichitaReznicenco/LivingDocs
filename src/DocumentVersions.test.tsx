import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { deleteCharForward, undo } from "@codemirror/commands";
import { mockIPC } from "@tauri-apps/api/mocks";
import { describe, expect, it, vi } from "vitest";

import type { DiffBlock, DocumentView, OriginalVersion, SaveOutcome } from "./api";
import { DocumentModal } from "./DocumentModal";
import { editorIn, editorRoot, textIn, typeOver } from "./test-editor";

const ROOT = "D:\\cafe";
const LETTER = "docs/client/originals/brief.md";
const CAME = "# Письмо\n\nДесять столиков.\nСкидка 10%.\n";

const today = new Date();
const two = (value: number) => String(value).padStart(2, "0");
const at = (time: string) => `${today.getFullYear()}-${two(today.getMonth() + 1)}-${two(today.getDate())}T${time}:00+02:00`;

const AS_CAME: OriginalVersion = { name: "as-came", kind: "as_came", saved_at: null, added: 0, removed: 0 };
const FIRST: OriginalVersion = { name: "2026-12-24T09-32-00-000Z", kind: "edit", number: 1, saved_at: at("11:32"), added: 1, removed: 1 };
const NOW: OriginalVersion = { name: "now", kind: "now", saved_at: at("11:40"), added: 2, removed: 1 };

const BLOCKS: Record<string, DiffBlock[]> = {
  "as-came": [{ kind: "unchanged", old_start: 1, new_start: 1, lines: ["# Письмо", "", "Десять столиков.", "Скидка 10%."] }],
  [FIRST.name]: [
    { kind: "unchanged", old_start: 1, new_start: 1, lines: ["# Письмо", ""] },
    { kind: "removed", old_start: 3, new_start: 3, lines: ["Десять столиков."] },
    { kind: "added", old_start: 4, new_start: 3, lines: ["Двенадцать столиков."] },
    { kind: "unchanged", old_start: 4, new_start: 4, lines: ["Скидка 10%."] },
  ],
  now: [{ kind: "added", old_start: 5, new_start: 5, lines: ["Спасибо!"] }],
};

type Call = { cmd: string; args: Record<string, unknown> };

/** Opens the letter as a file of the project; each command answers from what the test keeps on its «disk». */
async function open({
  path = LETTER,
  kind = "client",
  versions = [NOW, FIRST, AS_CAME],
  save = () => ({ state: "saved", sha256: "saved" }),
  restore = () => ({ state: "saved", sha256: "restored" }),
  list,
}: {
  path?: string;
  kind?: DocumentView["kind"];
  versions?: OriginalVersion[];
  save?: () => SaveOutcome | Promise<SaveOutcome>;
  restore?: () => SaveOutcome | Promise<SaveOutcome>;
  list?: () => OriginalVersion[] | Promise<OriginalVersion[]>;
} = {}) {
  const calls: Call[] = [];
  const disk = { text: CAME, sha256: "came" };
  mockIPC(async (cmd, args): Promise<unknown> => {
    const { text, version } = (args ?? {}) as Record<string, string>;
    calls.push({ cmd, args: args as Record<string, unknown> });
    if (cmd === "document_source") return { path, ...disk };
    if (cmd === "file_problems") return { text, problems: [], notes: [] };
    if (cmd === "readable_text") return text;
    if (cmd === "original_versions") return list ? list() : versions;
    if (cmd === "version_changes") return BLOCKS[version];
    if (cmd === "save_document") {
      const outcome = await save();
      if (outcome.state === "saved") Object.assign(disk, { text, sha256: outcome.sha256 });
      return outcome;
    }
    if (cmd === "restore_version") {
      const outcome = await restore();
      if (outcome.state === "saved") Object.assign(disk, { text: "# Письмо\n\nВозвращено.\n", sha256: outcome.sha256 });
      return outcome;
    }
    throw new Error(`unexpected command ${cmd}`);
  });
  const view: DocumentView = { path, kind, page: null, before: CAME, marked: null, after: "" };
  const onClose = vi.fn();
  render(<DocumentModal opened={{ state: "shown", view, cited: null, root: ROOT }} onClose={onClose} />);
  const dialog = screen.getByRole("dialog", { name: path });
  await waitFor(() => expect(within(dialog).queryByRole("button", { name: "Сохранить" })).not.toBeNull());
  const of = (cmd: string) => calls.filter((call) => call.cmd === cmd).map((call) => call.args);
  return { dialog, of, onClose };
}

const list = (dialog: HTMLElement) => within(dialog).findByRole("complementary", { name: "Версии" });
const rows = (aside: HTMLElement) => within(aside).getAllByRole("listitem").map((row) => row.textContent);
const look = (dialog: HTMLElement, name: string) => within(dialog).getByRole("radio", { name });
const choose = (aside: HTMLElement, name: RegExp) => fireEvent.click(within(aside).getByRole("button", { name }));
const changes = (dialog: HTMLElement) => dialog.querySelector(".modal-text--changes");

describe("DocumentModal — the versions of an original", () => {
  it("lists them beside the letter, the present one first and the letter as it came last", async () => {
    const { dialog } = await open();

    const aside = await list(dialog);

    expect(rows(aside)).toEqual([
      "Сейчассегодня 11:40добавлено 2, убрано 1",
      "Правка 1сегодня 11:32добавлено 1, убрано 1",
      "Как пришлодо первой правкиоригинал, не меняется",
    ]);
    expect(aside.querySelector("[aria-current]")).toBeNull();
    expect(look(dialog, "Оформлено")).toHaveAttribute("aria-checked", "true");
  });

  it("shows a chosen version against the letter as it came, and goes back to the letter by the other looks", async () => {
    const { dialog, of } = await open();
    fireEvent.click(look(dialog, "Исходник"));
    await waitFor(() => expect(editorRoot(dialog)).not.toBeNull());
    typeOver(dialog, "Скидка 10%", "Скидка 12%");
    const aside = await list(dialog);

    choose(aside, /^Правка 1/);

    expect(look(dialog, "Изменения")).toHaveAttribute("aria-checked", "true");
    expect(within(aside).getByRole("button", { name: /^Правка 1/ })).toHaveAttribute("aria-current", "true");
    expect(await within(dialog).findByRole("region", { name: "Добавлено" })).toHaveTextContent("Двенадцать столиков.");
    expect(changes(dialog)).toHaveTextContent("Правка 1: что отличается от письма, как оно пришло");
    expect(of("version_changes")).toEqual([{ root: ROOT, path: LETTER, version: FIRST.name }]);
    expect(within(dialog).queryByRole("button", { name: "Оформить" })).toBeNull();

    fireEvent.click(look(dialog, "Исходник"));
    expect(changes(dialog)).toBeNull();
    expect(aside.querySelector("[aria-current]")).toBeNull();
    expect(textIn(dialog)).toContain("Скидка 12%");
    act(() => void undo(editorIn(dialog)));
    expect(textIn(dialog)).toBe(CAME);
  });

  it("opens «Изменения» at the present version, and shows the letter as it came whole", async () => {
    const { dialog } = await open();
    const aside = await list(dialog);

    fireEvent.click(look(dialog, "Изменения"));
    expect(await within(dialog).findByRole("region", { name: "Добавлено" })).toHaveTextContent("Спасибо!");
    expect(within(aside).queryByRole("button", { name: "Вернуть эту версию" })).toBeNull();

    choose(aside, /^Как пришло/);
    await waitFor(() => expect(changes(dialog)).toHaveTextContent("Так письмо пришло"));
    expect(await within(dialog).findByText("Десять столиков.")).toBeVisible();
  });

  it("has neither the list nor «Изменения» for a letter never edited, and gets them with the first save", async () => {
    let edited = false;
    const { dialog, of } = await open({
      list: () => (edited ? [{ ...NOW, added: 1 }, AS_CAME] : []),
      save: () => {
        edited = true;
        return { state: "saved", sha256: "saved" };
      },
    });
    await waitFor(() => expect(of("original_versions")).toHaveLength(1));
    expect(within(dialog).queryByRole("complementary", { name: "Версии" })).toBeNull();
    expect(within(dialog).queryByRole("radio", { name: "Изменения" })).toBeNull();

    fireEvent.click(look(dialog, "Исходник"));
    await waitFor(() => expect(editorRoot(dialog)).not.toBeNull());
    typeOver(dialog, "Скидка 10%", "Скидка 12%");
    fireEvent.click(within(dialog).getByRole("button", { name: "Сохранить" }));

    expect(rows(await list(dialog))).toHaveLength(2);
    act(() => void undo(editorIn(dialog)));
    expect(textIn(dialog)).toBe(CAME);
  });

  it("asks nothing about the versions of a file that is not the client's", async () => {
    const text = "# Решение\n";
    const asked: string[] = [];
    mockIPC((cmd) => {
      asked.push(cmd);
      return cmd === "document_source" ? { path: "docs/a.md", text, sha256: "1" } : { text, problems: [], notes: [] };
    });
    const view: DocumentView = { path: "docs/a.md", kind: "docs", page: null, before: text, marked: null, after: "" };
    render(<DocumentModal opened={{ state: "shown", view, cited: null, root: ROOT }} onClose={() => {}} />);
    await waitFor(() => expect(asked).toContain("file_problems"));

    expect(asked).not.toContain("original_versions");
  });

  it("says so of an edit that differs in nothing from the letter as it came", async () => {
    const { dialog } = await open({ versions: [{ ...NOW, added: 0, removed: 0 }, FIRST, AS_CAME] });
    const aside = await list(dialog);
    expect(rows(aside)[0]).toBe("Сейчассегодня 11:40как пришло");

    fireEvent.click(look(dialog, "Изменения"));

    expect(changes(dialog)).toHaveTextContent("Сейчас: не отличается от письма, как оно пришло");
  });

  it("knows an original by its place, whatever layer a person marked it with", async () => {
    const { dialog } = await open({ kind: "docs" });

    expect(rows(await list(dialog))).toHaveLength(3);
  });

  it("goes back to the source of an original that is no Markdown", async () => {
    const { dialog } = await open({ path: "docs/client/originals/menu.json" });
    const aside = await list(dialog);
    choose(aside, /^Правка 1/);
    expect(look(dialog, "Изменения")).toHaveAttribute("aria-checked", "true");
    expect(within(dialog).queryByRole("radio", { name: "Оформлено" })).toBeNull();

    fireEvent.click(look(dialog, "Исходник"));

    expect(look(dialog, "Исходник")).toHaveAttribute("aria-checked", "true");
    expect(textIn(dialog)).toBe(CAME);
  });

  it("brings a version back, reads the letter anew and shows it among the others", async () => {
    let back = false;
    const second: OriginalVersion = { name: "2026-12-24T09-40-00-000Z", kind: "edit", number: 2, saved_at: at("11:40"), added: 2, removed: 1 };
    const { dialog, of } = await open({
      list: () => (back ? [{ ...NOW, added: 1 }, second, FIRST, AS_CAME] : [NOW, FIRST, AS_CAME]),
      restore: () => {
        back = true;
        return { state: "saved", sha256: "restored" };
      },
    });
    fireEvent.click(look(dialog, "Исходник"));
    await waitFor(() => expect(editorRoot(dialog)).not.toBeNull());
    const aside = await list(dialog);
    choose(aside, /^Правка 1/);

    fireEvent.click(within(aside).getByRole("button", { name: "Вернуть эту версию" }));

    await waitFor(() => expect(rows(aside)).toHaveLength(4));
    expect(of("restore_version")).toEqual([{ root: ROOT, path: LETTER, version: FIRST.name, base: "came" }]);
    expect(within(aside).getByRole("button", { name: /^Сейчас/ })).toHaveAttribute("aria-current", "true");
    expect(within(dialog).getByRole("status", { name: "Правки" })).toHaveTextContent("Версия возвращена");
    fireEvent.click(look(dialog, "Исходник"));
    expect(textIn(dialog)).toBe("# Письмо\n\nВозвращено.\n");
  });

  it("asks about edits not saved before a version takes their place", async () => {
    const { dialog, of } = await open();
    fireEvent.click(look(dialog, "Исходник"));
    await waitFor(() => expect(editorRoot(dialog)).not.toBeNull());
    typeOver(dialog, "Скидка 10%", "Скидка 12%");
    const aside = await list(dialog);
    choose(aside, /^Как пришло/);
    const back = () => fireEvent.click(within(aside).getByRole("button", { name: "Вернуть эту версию" }));
    const answer = (name: string) => fireEvent.click(within(screen.getByRole("alertdialog")).getByRole("button", { name }));

    back();
    answer("Вернуться");
    expect(of("restore_version")).toEqual([]);

    back();
    answer("Сохранить");
    await waitFor(() => expect(of("restore_version")).toHaveLength(1));
    expect(of("save_document")).toHaveLength(1);
    expect(of("restore_version")[0].base).toBe("saved");
    await waitFor(() => expect(within(dialog).getByRole("status", { name: "Правки" })).toHaveTextContent("Версия возвращена"));

    fireEvent.click(look(dialog, "Исходник"));
    typeOver(dialog, "Возвращено.", "Иначе.");
    choose(aside, /^Правка 1/);
    back();
    answer("Не сохранять");
    await waitFor(() => expect(of("restore_version")).toHaveLength(2));
    expect(of("save_document")).toHaveLength(1);
    await waitFor(() => expect(textIn(dialog)).toBe("# Письмо\n\nВозвращено.\n"));
    expect(within(dialog).getByRole("button", { name: "Сохранить" })).toBeDisabled();
  });

  it.each<[string, SaveOutcome, string]>([
    ["once it is back", { state: "saved", sha256: "restored" }, "# Письмо\n\nВозвращено.\n"],
    ["once it could not be brought back", { state: "changed", sha256: "theirs" }, CAME],
  ])("takes no typing while a version comes back, as it would be gone with the text, and takes it %s", async (_when, outcome, text) => {
    let end: (outcome: SaveOutcome) => void = () => {};
    const { dialog, of } = await open({ restore: () => new Promise((resolve) => (end = resolve)) });
    /** Presses Delete at the start of the letter, as a person does; whether it took a character. */
    const press = () => {
      let taken = false;
      act(() => void (taken = deleteCharForward(editorIn(dialog))));
      return taken;
    };
    const aside = await list(dialog);
    choose(aside, /^Правка 1/);
    fireEvent.click(within(aside).getByRole("button", { name: "Вернуть эту версию" }));
    fireEvent.click(look(dialog, "Исходник"));
    await waitFor(() => expect(editorRoot(dialog)).not.toBeNull());
    await waitFor(() => expect(of("restore_version")).toHaveLength(1));

    expect(press()).toBe(false);
    expect(textIn(dialog)).toBe(CAME);

    await act(async () => end(outcome));
    await waitFor(() => expect(textIn(dialog)).toBe(text));
    await waitFor(() => expect(press()).toBe(true));
    expect(textIn(dialog)).toBe(text.slice(1));
  });

  it("does not bring a version back over a letter changed on disk, and says so", async () => {
    const { dialog } = await open({ restore: () => ({ state: "changed", sha256: "theirs" }) });
    const aside = await list(dialog);
    choose(aside, /^Правка 1/);

    fireEvent.click(within(aside).getByRole("button", { name: "Вернуть эту версию" }));

    expect(await within(dialog).findByRole("alert")).toHaveTextContent("Файл изменился на диске — версия не возвращена");
    expect(within(dialog).queryByRole("button", { name: "Всё равно сохранить" })).toBeNull();
    fireEvent.click(within(dialog).getByRole("button", { name: "Перечитать" }));
    await waitFor(() => expect(within(dialog).queryByRole("alert")).toBeNull());
  });

  it("keeps the typed text and says why when the version of an edit could not be kept", async () => {
    const message = `Документ ${LETTER} не записан: версия не сохранена (отказано в доступе), письмо не изменено`;
    const { dialog } = await open({ save: () => Promise.reject({ kind: "internal", message }) });
    fireEvent.click(look(dialog, "Исходник"));
    await waitFor(() => expect(editorRoot(dialog)).not.toBeNull());
    typeOver(dialog, "Скидка 10%", "Скидка 12%");

    fireEvent.click(within(dialog).getByRole("button", { name: "Сохранить" }));

    expect(await within(dialog).findByRole("alert")).toHaveTextContent("версия не сохранена (отказано в доступе), письмо не изменено");
    expect(textIn(dialog)).toContain("Скидка 12%");
  });

  it("says why when the versions cannot be read, the letter still shown", async () => {
    const { dialog } = await open({ list: () => Promise.reject({ kind: "refused", message: `${LETTER}: папка версий — ссылка` }) });

    expect(await within(dialog).findByText(/Версии не прочитаны: .*папка версий — ссылка/)).toBeInTheDocument();
    expect(within(dialog).getByText("Десять столиков.", { exact: false })).toBeInTheDocument();
  });
});
