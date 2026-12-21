import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";

import type { DocumentSource } from "./api";
import { DocumentTab } from "./DocumentTab";
import { callsOf, mockWindow } from "./test-backend";

const ROOT = "D:\\LivingDocs";
const TEXT = "# Решение\n\nБерём Rust.\n\n## Контекст\n\nНужна скорость.\n\n## Итог\n\nЯдро на Rust.";
const view = (path: string): DocumentSource => ({ path, text: TEXT, sha256: "sha-text" });

const originalScroll = Element.prototype.scrollIntoView;

afterEach(() => {
  Element.prototype.scrollIntoView = originalScroll;
});

describe("DocumentTab", () => {
  describe("editing", () => {
    it("puts the file's markdown in the field, and what is typed shows at once in the view and the outline (С5л)", async () => {
      mockWindow({ document_source: ({ path }) => view(path as string) });
      const user = userEvent.setup();
      render(<DocumentTab root={ROOT} path="docs/decision.md" />);
      await screen.findByText("Берём Rust.");

      await user.click(screen.getByRole("button", { name: "Править весь файл" }));
      const field = screen.getByRole("textbox", { name: "Текст документа" });
      expect(field).toHaveValue(TEXT);
      await user.type(field, "{Enter}{Enter}## Риски{Enter}{Enter}Лимиты Gemini.");

      const outline = screen.getByRole("navigation", { name: "Оглавление" });
      expect(within(outline).getAllByRole("button").map((item) => item.textContent)).toEqual(["Решение", "Контекст", "Итог ●", "Риски ●"]);
      await user.click(screen.getByRole("radio", { name: "Просмотр" }));
      expect(screen.getByRole("heading", { name: "Риски" })).toBeInTheDocument();
      expect(screen.getByText("Лимиты Gemini.")).toBeInTheDocument();
      expect(screen.getByRole("radio", { name: "Просмотр" })).toHaveAttribute("aria-checked", "true");
    });

    it("puts the caret on a heading's line when it is clicked in the outline while editing", async () => {
      mockWindow({ document_source: ({ path }) => view(path as string) });
      const user = userEvent.setup();
      render(<DocumentTab root={ROOT} path="docs/decision.md" />);
      await screen.findByText("Берём Rust.");
      await user.click(screen.getByRole("button", { name: "Править весь файл" }));

      await user.click(within(screen.getByRole("navigation", { name: "Оглавление" })).getByRole("button", { name: "Итог" }));

      const field = screen.getByRole("textbox", { name: "Текст документа" }) as HTMLTextAreaElement;
      expect(field).toHaveFocus();
      expect(field.selectionStart).toBe(TEXT.indexOf("## Итог"));
    });

    it("shows the lines added and removed against the file on disk, counted on the button (С5л)", async () => {
      const calls = mockWindow({
        document_source: ({ path }) => view(path as string),
        document_changes: () => [
          {
            kind: "unchanged",
            old_start: 1,
            new_start: 1,
            lines: ["# Решение", "", "Берём Rust.", "", "## Контекст", "", "Нужна скорость.", "", "## Итог", ""],
          },
          { kind: "removed", old_start: 11, new_start: 11, lines: ["Ядро на Rust."] },
          { kind: "added", old_start: 12, new_start: 11, lines: ["Ядро на Go."] },
        ],
      });
      const user = userEvent.setup();
      render(<DocumentTab root={ROOT} path="docs/decision.md" />);
      await screen.findByText("Берём Rust.");
      await user.click(screen.getByRole("radio", { name: "Изменения" }));
      expect(screen.getByText("Правок нет — документ совпадает с файлом на диске")).toBeInTheDocument();
      expect(callsOf(calls, "document_changes")).toEqual([]);

      await user.click(screen.getByRole("button", { name: "Править весь файл" }));
      const field = screen.getByRole("textbox", { name: "Текст документа" });
      await user.clear(field);
      await user.type(field, TEXT.replace("Ядро на Rust.", "Ядро на Go."));
      await user.click(await screen.findByRole("radio", { name: "Изменения · +1 −1" }));

      const row = (name: string) =>
        Array.from(screen.getByRole("region", { name }).querySelectorAll(".diff-row"), (line) =>
          Array.from(line.children, (cell) => cell.textContent),
        );
      expect(row("Удалено")).toEqual([["11", "", "−", "Ядро на Rust."]]);
      expect(row("Добавлено")).toEqual([["", "11", "+", "Ядро на Go."]]);
      expect(screen.getByText("без изменений · 10 строк").closest("details")).not.toHaveAttribute("open");
      const counted = callsOf(calls, "document_changes");
      expect(counted[counted.length - 1]).toEqual({
        root: ROOT,
        path: "docs/decision.md",
        text: TEXT.replace("Ядро на Rust.", "Ядро на Go."),
      });
    });
  });

  describe("editing by section", () => {
    const outlineItems = () =>
      within(screen.getByRole("navigation", { name: "Оглавление" }))
        .getAllByRole("button")
        .map((item) => item.textContent);

    async function openDocument(text = TEXT) {
      const calls = mockWindow({
        document_source: ({ path }) => ({ ...view(path as string), text }),
        save_document: () => ({ state: "saved", sha256: "sha-saved" }),
      });
      const user = userEvent.setup();
      render(<DocumentTab root={ROOT} path="docs/decision.md" />);
      await screen.findByRole("navigation", { name: "Оглавление" });
      return { calls, user };
    }

    it("opens the markdown of that section only, in its place, the other sections staying laid out (С5л)", async () => {
      const { user } = await openDocument();

      await user.click(screen.getByRole("button", { name: "Правка раздела «Контекст»" }));

      expect(screen.getByRole("textbox", { name: "Раздел «Контекст»" })).toHaveValue("## Контекст\n\nНужна скорость.");
      expect(screen.getByRole("heading", { name: "Решение" })).toBeInTheDocument();
      expect(screen.getByRole("heading", { name: "Итог" })).toBeInTheDocument();
      expect(screen.queryByRole("heading", { name: "Контекст" })).not.toBeInTheDocument();
      expect(screen.queryByRole("textbox", { name: "Текст документа" })).not.toBeInTheDocument();

      await user.click(screen.getByRole("button", { name: "Готово" }));
      expect(screen.getByRole("heading", { name: "Контекст" })).toBeInTheDocument();
      expect(screen.queryByRole("textbox")).not.toBeInTheDocument();
    });

    it("keeps edits of two sections, marks both in the outline, and saves the whole file with both (С5л)", async () => {
      const { calls, user } = await openDocument();

      await user.click(screen.getByRole("button", { name: "Правка раздела «Контекст»" }));
      await user.type(screen.getByRole("textbox", { name: "Раздел «Контекст»" }), " И память.");
      await user.click(screen.getByRole("button", { name: "Правка раздела «Итог»" }));
      await user.type(screen.getByRole("textbox", { name: "Раздел «Итог»" }), " Точно.");

      expect(screen.queryByRole("textbox", { name: "Раздел «Контекст»" })).not.toBeInTheDocument();
      expect(screen.getByText("Нужна скорость. И память.")).toBeInTheDocument();
      expect(outlineItems()).toEqual(["Решение", "Контекст ●", "Итог ●"]);
      expect(screen.getByText("● не сохранено")).toBeInTheDocument();

      await user.click(screen.getByRole("button", { name: "Сохранить" }));

      expect(await screen.findByText("Сохранено в docs/decision.md")).toBeInTheDocument();
      expect(callsOf(calls, "save_document")).toEqual([
        {
          root: ROOT,
          path: "docs/decision.md",
          text: TEXT.replace("Нужна скорость.", "Нужна скорость. И память.").replace("Ядро на Rust.", "Ядро на Rust. Точно."),
          base: "sha-text",
        },
      ]);
      expect(outlineItems()).toEqual(["Решение", "Контекст", "Итог"]);
      expect(screen.queryByText("● не сохранено")).not.toBeInTheDocument();
    });

    it("puts the caret in the field of each section opened, the second one too", async () => {
      const { user } = await openDocument();

      await user.click(screen.getByRole("button", { name: "Правка раздела «Контекст»" }));
      expect(screen.getByRole("textbox", { name: "Раздел «Контекст»" })).toHaveFocus();
      await user.click(screen.getByRole("button", { name: "Правка раздела «Итог»" }));

      expect(screen.getByRole("textbox", { name: "Раздел «Итог»" })).toHaveFocus();
    });

    it("counts the outline and the marks from the new text once an edited heading splits the section", async () => {
      const { user } = await openDocument();
      await user.click(screen.getByRole("button", { name: "Правка раздела «Контекст»" }));
      const field = screen.getByRole("textbox", { name: "Раздел «Контекст»" });

      await user.clear(field);
      await user.type(field, "## Контекст\n\nНужна\n\n## Скорость\n\nтеперь раздел.");

      expect(field).toHaveValue("## Контекст\n\nНужна\n\n## Скорость\n\nтеперь раздел.");
      expect(outlineItems()).toEqual(["Решение", "Контекст ●", "Скорость ●", "Итог"]);
      await user.click(screen.getByRole("button", { name: "Готово" }));
      expect(screen.getByRole("heading", { name: "Скорость" })).toBeInTheDocument();
      expect(screen.getByRole("button", { name: "Правка раздела «Скорость»" })).toBeInTheDocument();
    });

    it("makes the text before the first heading the section «Вступление», and offers none for blank lines", async () => {
      const { user } = await openDocument(`Кратко о решении.\n\n${TEXT}`);

      expect(outlineItems()).toEqual(["Вступление", "Решение", "Контекст", "Итог"]);
      await user.click(screen.getByRole("button", { name: "Правка раздела «Вступление»" }));
      await user.type(screen.getByRole("textbox", { name: "Раздел «Вступление»" }), " Подробно ниже.");
      expect(outlineItems()).toEqual(["Вступление ●", "Решение", "Контекст", "Итог"]);
    });

    it("offers no «Вступление» when only blank lines stand before the first heading", async () => {
      await openDocument(`\n\n${TEXT}`);

      expect(outlineItems()).toEqual(["Решение", "Контекст", "Итог"]);
      expect(screen.queryByRole("button", { name: "Правка раздела «Вступление»" })).not.toBeInTheDocument();
    });
  });

  it("lists the document's headings and scrolls to the one clicked in the outline (С5е)", async () => {
    mockWindow({ document_source: ({ path }) => view(path as string) });
    const scrolled: Element[] = [];
    Element.prototype.scrollIntoView = function (this: Element) {
      scrolled.push(this);
    };
    const user = userEvent.setup();
    render(<DocumentTab root={ROOT} path="docs/decision.md" />);
    const outline = await screen.findByRole("navigation", { name: "Оглавление" });

    await user.click(within(outline).getByRole("button", { name: "Итог" }));

    expect(scrolled).toEqual([screen.getByRole("heading", { name: "Итог" })]);
  });

  it("lays out the document as the file window does: tasks with checkboxes, nested lists, links that lead nowhere (С5)", async () => {
    const brief = [
      "# F-001",
      "",
      "Источник — [письмо заказчика](../originals/brief.md).",
      "",
      "- Шаги",
      "  - Бариста вводит имя",
      "",
      "## Готово, когда",
      "",
      "- [x] ACC-01. Скидка с шестого заказа",
      "- [ ] ACC-02. Новый гость без скидки",
    ].join("\n");
    mockWindow({ document_source: ({ path }) => ({ ...view(path as string), text: brief }) });
    const user = userEvent.setup();
    render(<DocumentTab root={ROOT} path="docs/client/F-001.md" />);
    await screen.findByRole("navigation", { name: "Оглавление" });

    const [done, open] = screen.getAllByRole("checkbox");
    expect(done).toBeChecked();
    expect(open).not.toBeChecked();
    expect(screen.getByText("ACC-02. Новый гость без скидки")).toBeInTheDocument();
    expect(screen.getByText("Бариста вводит имя").closest("ul")?.parentElement?.closest("ul")).not.toBeNull();
    const link = screen.getByRole("link", { name: "письмо заказчика" });
    expect(link).toHaveAttribute("title", "../originals/brief.md");
    const clicked = new MouseEvent("click", { bubbles: true, cancelable: true });
    link.dispatchEvent(clicked);
    expect(clicked.defaultPrevented).toBe(true);
    await user.click(screen.getByRole("button", { name: "Правка раздела «Готово, когда»" }));
    expect(screen.getByRole("textbox", { name: "Раздел «Готово, когда»" })).toHaveValue(
      "## Готово, когда\n\n- [x] ACC-01. Скидка с шестого заказа\n- [ ] ACC-02. Новый гость без скидки",
    );
  });

  it("keeps a code block line by line, its `#` lines out of the outline, and lays out a table and a quote", async () => {
    const adr = [
      "# Установка",
      "```bash",
      "# install",
      "npm ci",
      "```",
      "| Шаг | Файлы |",
      "|---|---|",
      "| 1 | `a.ts` |",
      "> Решение принято на голосовании.",
    ].join("\n");
    mockWindow({ document_source: ({ path }) => ({ ...view(path as string), text: adr }) });
    render(<DocumentTab root={ROOT} path="docs/adr/0001.md" />);
    const outline = await screen.findByRole("navigation", { name: "Оглавление" });

    expect(within(outline).getAllByRole("button").map((item) => item.textContent)).toEqual(["Установка"]);
    expect(document.querySelector("pre code")?.textContent).toBe("# install\nnpm ci");
    const table = screen.getByRole("table");
    expect(within(table).getAllByRole("columnheader").map((cell) => cell.textContent)).toEqual(["Шаг", "Файлы"]);
    expect(within(table).getAllByRole("cell").map((cell) => cell.textContent)).toEqual(["1", "a.ts"]);
    expect(screen.getByText("Решение принято на голосовании.").closest("blockquote")).not.toBeNull();
  });
});
