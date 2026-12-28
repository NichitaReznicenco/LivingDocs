import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { DocumentView } from "./api";
import { DocumentModal, Opened } from "./DocumentModal";

const REQUEST = [
  "# F-002. Скидка постоянным гостям",
  "",
  "> [!IMPORTANT]",
  "> **Зачем мне это:** постоянные гости — основа кофейни.",
  "",
  "- **Источник:** [письмо заказчика](../originals/brief.md)",
  "",
  "## Требования",
  "",
  "| ID | Требование |",
  "|---|---|",
  "| **REQ-004** | Постоянный гость — тот, у кого уже было пять заказов |",
  "| **REQ-005** | Скидка 10% на весь заказ |",
  "",
  "- [ ] **ACC-03.** Пятый заказ — без скидки.",
  "",
].join("\n");

/** A file split around `quote`, as the window gets it from the app; no quote leaves nothing marked. */
function viewOf(path: string, text: string, quote: string | null, extra: Partial<DocumentView> = {}): DocumentView {
  if (quote === null) return { path, kind: "client", page: null, before: text, marked: null, after: "", ...extra };
  const at = text.indexOf(quote);
  if (at < 0) throw new Error(`no «${quote}» in the file`);
  return {
    path,
    kind: "client",
    page: null,
    before: text.slice(0, at),
    marked: quote,
    after: text.slice(at + quote.length),
    ...extra,
  };
}

function open(view: DocumentView, cited: string | null = "цитата") {
  const opened: Opened = { state: "shown", view, cited };
  render(<DocumentModal opened={opened} onClose={() => {}} />);
  return screen.getByRole("dialog", { name: view.page === null ? view.path : `${view.path}, стр. ${view.page}` });
}

/** The text of every mark in the window, in order: a quote across inline markup is marked piece by piece. */
const markedText = (dialog: HTMLElement) =>
  Array.from(dialog.querySelectorAll("mark"))
    .map((mark) => mark.textContent)
    .join("");

const RUST = "pub struct PackageEntry {\n    pub commit: Option<String>,\n}\n";

/** The numbered lines of the source shown in the window. */
const lines = (dialog: HTMLElement) => Array.from(dialog.querySelectorAll<HTMLElement>("[data-line]"));

describe("DocumentModal — source and code", () => {
  it("switches a Markdown file to its source, numbered and with the quote still marked", async () => {
    const quote = "Постоянный гость — тот, у кого уже было пять заказов";
    const dialog = open(viewOf("docs/client/features/F-002.md", REQUEST, quote));
    const view = within(dialog).getByRole("radiogroup", { name: "Вид файла" });
    expect(within(view).getByRole("radio", { name: "Оформлено" })).toHaveAttribute("aria-checked", "true");

    fireEvent.click(within(view).getByRole("radio", { name: "Исходник" }));

    expect(within(view).getByRole("radio", { name: "Исходник" })).toHaveAttribute("aria-checked", "true");
    expect(within(dialog).queryByRole("table")).toBeNull();
    expect(lines(dialog)).toHaveLength(REQUEST.split("\n").length);
    const row = lines(dialog).find((line) => line.querySelector("mark"));
    expect(row).toHaveAttribute("data-line", "12");
    expect(row).toHaveTextContent("| **REQ-004** | Постоянный гость");
    expect(markedText(dialog)).toBe(quote);
  });

  it("shows code numbered, without a switch, its quote in one mark per line", () => {
    const dialog = open(viewOf("crates/core/src/manifest.rs", RUST, "pub commit: Option<String>", { kind: "code" }));

    expect(within(dialog).queryByRole("radiogroup", { name: "Вид файла" })).toBeNull();
    expect(lines(dialog).map((line) => line.dataset.line)).toEqual(["1", "2", "3", "4"]);
    expect(dialog.querySelectorAll("mark")).toHaveLength(1);
    expect(markedText(dialog)).toBe("pub commit: Option<String>");
  });

  it("shows the code at once, before the highlighting is ready, and colours it once it is", async () => {
    const dialog = open(viewOf("crates/core/src/manifest.rs", RUST, null, { kind: "code" }));
    expect(lines(dialog)[0]).toHaveTextContent("pub struct PackageEntry {");

    await waitFor(() => expect(dialog.querySelector("[data-line] [style*='color']")).not.toBeNull(), { timeout: 10_000 });
    const token = dialog.querySelector<HTMLElement>("[data-line] [style*='color']")!;
    expect(token.style.getPropertyValue("--shiki-dark")).not.toBe("");
    expect(lines(dialog)[1]).toHaveTextContent("pub commit: Option<String>,");
  });

  it("shows a very large file plain, without highlighting it", async () => {
    const big = Array.from({ length: 6000 }, (_, index) => `  "key${index}": ${index},`).join("\n");
    const dialog = open(viewOf("package-lock.json", `{\n${big}\n}`, null, { kind: "code" }));
    cleanup();
    const small = open(viewOf("package.json", '{\n  "name": "x"\n}', null, { kind: "code" }));
    await waitFor(() => expect(small.querySelector("[data-line] [style*='color']")).not.toBeNull(), { timeout: 10_000 });
    cleanup();
    const again = open(viewOf("package-lock.json", `{\n${big}\n}`, null, { kind: "code" }));
    await new Promise((resolve) => setTimeout(resolve, 200));

    expect(dialog.querySelector("[data-line] [style*='color']")).toBeNull();
    expect(again.querySelector("[data-line] [style*='color']")).toBeNull();
    expect(again.querySelectorAll("[data-line]")).toHaveLength(6002);
  }, 20_000);

  it("shows a page of a PDF as its text, as before", () => {
    const view = viewOf("docs/client/originals/brief.pdf", "Вторая страница.\n\nОтчёт пишется на\nрусском.", "Отчёт пишется на\nрусском", { page: 2 });
    const dialog = open(view);

    expect(lines(dialog)).toHaveLength(0);
    expect(within(dialog).queryByRole("radiogroup", { name: "Вид файла" })).toBeNull();
    expect(markedText(dialog)).toBe("Отчёт пишется на\nрусском");
  });

  it("shows a file of an unknown kind as plain numbered text", () => {
    const dialog = open(viewOf("tools/run.xyz", "first line\nsecond line", "second", { kind: "code" }));

    expect(lines(dialog).map((line) => line.textContent)).toEqual(["first line", "second line"]);
    expect(markedText(dialog)).toBe("second");
  });
});

describe("DocumentModal — a Markdown file laid out", () => {
  it("shows headings, a table and a note laid out, not their markup", () => {
    const dialog = open(viewOf("docs/client/features/F-002.md", REQUEST, null));

    expect(within(dialog).getByRole("heading", { name: "F-002. Скидка постоянным гостям" })).toBeInTheDocument();
    expect(within(dialog).getByRole("heading", { name: "Требования" })).toBeInTheDocument();
    const table = within(dialog).getByRole("table");
    expect(within(table).getByRole("columnheader", { name: "Требование" })).toBeInTheDocument();
    expect(within(table).getByRole("cell", { name: "REQ-004" })).toBeInTheDocument();
    expect(within(dialog).getByRole("note")).toHaveTextContent("Зачем мне это: постоянные гости — основа кофейни.");
    expect(within(dialog).getByRole("checkbox", { name: "ACC-03. Пятый заказ — без скидки." })).not.toBeChecked();
    expect(dialog).not.toHaveTextContent("|---|");
    expect(dialog).not.toHaveTextContent("**");
  });

  it("keeps the items of a tight list close, without a paragraph each, and a loose list's items apart", () => {
    const dialog = open(viewOf("docs/list.md", "- один\n- два\n\n---\n\n- три\n\n- четыре\n", null, { kind: "docs" }));
    const [tight, loose] = within(dialog).getAllByRole("list");

    expect(within(tight).getByText("один").tagName).toBe("LI");
    expect(within(loose).getByText("три").tagName).toBe("P");
  });

  it("drops the marker of a note whose text goes on in plain text", () => {
    const dialog = open(viewOf("docs/note.md", "> [!IMPORTANT]\n> Скидка действует всегда.\n", null, { kind: "docs" }));

    expect(within(dialog).getByRole("note")).toHaveTextContent("ВажноСкидка действует всегда.");
    expect(dialog).not.toHaveTextContent("[!IMPORTANT]");
  });

  it("marks only the quote in a list item and a note wrapped over several lines", () => {
    const item = "- NFR-003 Документы уходят\n  в блокнот только с разрешения.\n";
    const inItem = open(viewOf("docs/client/project.md", item, "в блокнот"));
    expect(markedText(inItem)).toBe("в блокнот");
    cleanup();

    const note = "> [!NOTE]\n> Отчёт пишется\n> на русском языке.\n";
    const inNote = open(viewOf("docs/note.md", note, "на русском", { kind: "docs" }));
    expect(markedText(inNote)).toBe("на русском");
  });

  it("marks the quote inside a table cell, and only the visible text of a quote across bold", () => {
    const inCell = open(
      viewOf("docs/client/features/F-002.md", REQUEST, "Постоянный гость — тот, у кого уже было пять заказов"),
    );
    expect(markedText(inCell)).toBe("Постоянный гость — тот, у кого уже было пять заказов");
    expect(within(inCell).getByRole("cell", { name: /Постоянный гость/ }).querySelector("mark")).not.toBeNull();
  });

  it("leaves the markup of a quote across bold out of the mark", () => {
    const text = "# Общие требования\n\n- **NFR-003** Документы уходят в блокнот только с разрешения.\n";
    const dialog = open(viewOf("docs/client/project.md", text, "NFR-003** Документы уходят в блокнот только с разрешения"));

    expect(markedText(dialog)).toBe("NFR-003 Документы уходят в блокнот только с разрешения");
    expect(within(dialog).getByText("NFR-003").tagName).toBe("MARK");
  });

  it("says the fragment is gone above the laid-out file", () => {
    const dialog = open(viewOf("docs/client/features/F-002.md", REQUEST, null), "Пятый заказ без скидки");

    expect(dialog).toHaveTextContent("Файл изменился после синхронизации — фрагмент не найден.");
    expect(within(dialog).getByRole("heading", { name: "Требования" })).toBeInTheDocument();
  });

  it("keeps the window where it is on a click of a link", () => {
    const dialog = open(viewOf("docs/client/features/F-002.md", REQUEST, null));

    const link = within(dialog).getByRole("link", { name: "письмо заказчика" });
    expect(link).toHaveAttribute("title", "../originals/brief.md");
    expect(fireEvent.click(link)).toBe(false);
  });

  it("shows raw HTML of the file as text, never as markup", () => {
    const text = "# Заметки\n\n<script>window.hacked = true</script>\n\nТекст <img src=x onerror=alert(1)> дальше.\n";
    const dialog = open(viewOf("docs/notes.md", text, null, { kind: "docs" }));

    expect(dialog.querySelector("script")).toBeNull();
    expect(dialog.querySelector("img")).toBeNull();
    expect(dialog).toHaveTextContent("<script>window.hacked = true</script>");
    expect(dialog).toHaveTextContent("<img src=x onerror=alert(1)>");
  });
});
