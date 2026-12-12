import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";

import type { DocumentView } from "./api";
import { DocumentTab } from "./DocumentTab";
import { mockWindow } from "./test-backend";

const ROOT = "D:\\LivingDocs";
const TEXT = "# Решение\n\nБерём Rust.\n\n## Контекст\n\nНужна скорость.\n\n## Итог\n\nЯдро на Rust.";
const view = (path: string): DocumentView => ({ path, kind: "docs", page: null, before: TEXT, marked: null, after: "" });

const originalScroll = Element.prototype.scrollIntoView;

afterEach(() => {
  Element.prototype.scrollIntoView = originalScroll;
});

describe("DocumentTab", () => {
  it("lists the document's headings and scrolls to the one clicked in the outline (С5е)", async () => {
    mockWindow({ open_file: ({ path }) => view(path as string) });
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
    mockWindow({ open_file: ({ path }) => ({ ...view(path as string), before: adr }) });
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
