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

      await user.click(screen.getByRole("radio", { name: "Правка" }));
      const field = screen.getByRole("textbox", { name: "Текст документа" });
      expect(field).toHaveValue(TEXT);
      await user.type(field, "{Enter}{Enter}## Риски{Enter}{Enter}Лимиты Gemini.");

      const outline = screen.getByRole("navigation", { name: "Оглавление" });
      expect(within(outline).getAllByRole("button").map((item) => item.textContent)).toEqual(["Решение", "Контекст", "Итог", "Риски"]);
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
      await user.click(screen.getByRole("radio", { name: "Правка" }));

      await user.click(within(screen.getByRole("navigation", { name: "Оглавление" })).getByRole("button", { name: "Итог" }));

      const field = screen.getByRole("textbox", { name: "Текст документа" }) as HTMLTextAreaElement;
      expect(field).toHaveFocus();
      expect(field.selectionStart).toBe(TEXT.indexOf("## Итог"));
    });

    it("shows the lines added and removed against the file on disk, counted on the button (С5л)", async () => {
      const calls = mockWindow({
        document_source: ({ path }) => view(path as string),
        document_changes: () => [
          { kind: "unchanged", lines: ["# Решение", "", "Берём Rust.", "", "## Контекст", "", "Нужна скорость.", "", "## Итог", ""] },
          { kind: "removed", lines: ["Ядро на Rust."] },
          { kind: "added", lines: ["Ядро на Go."] },
        ],
      });
      const user = userEvent.setup();
      render(<DocumentTab root={ROOT} path="docs/decision.md" />);
      await screen.findByText("Берём Rust.");
      await user.click(screen.getByRole("radio", { name: "Изменения" }));
      expect(screen.getByText("Правок нет — документ совпадает с файлом на диске")).toBeInTheDocument();
      expect(callsOf(calls, "document_changes")).toEqual([]);

      await user.click(screen.getByRole("radio", { name: "Правка" }));
      const field = screen.getByRole("textbox", { name: "Текст документа" });
      await user.clear(field);
      await user.type(field, TEXT.replace("Ядро на Rust.", "Ядро на Go."));
      await user.click(await screen.findByRole("radio", { name: "Изменения · +1 −1" }));

      expect(within(screen.getByRole("region", { name: "Удалено" })).getByText("Ядро на Rust.")).toBeInTheDocument();
      expect(within(screen.getByRole("region", { name: "Добавлено" })).getByText("Ядро на Go.")).toBeInTheDocument();
      const counted = callsOf(calls, "document_changes");
      expect(counted[counted.length - 1]).toEqual({
        root: ROOT,
        path: "docs/decision.md",
        text: TEXT.replace("Ядро на Rust.", "Ядро на Go."),
      });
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
