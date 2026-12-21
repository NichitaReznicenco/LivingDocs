import { render, screen, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import type { DocumentDraft } from "./api";
import { DraftModal } from "./DraftModal";

const NEW_DRAFT: DocumentDraft = {
  path: "docs/adr/0002-store.md",
  text: "# Хранение\n\nОбсуждение хранит приложение.\n",
  base_hash: null,
  diff: [{ kind: "added", old_start: 1, new_start: 1, lines: ["# Хранение", "", "Обсуждение хранит приложение."] }],
  warnings: [],
};

describe("DraftModal", () => {
  it("shows a new document as all added, its lines numbered from 1 (С4а)", () => {
    render(
      <DraftModal shown={{ draft: NEW_DRAFT, writing: false, failure: null }} onWrite={() => {}} onRework={() => {}} onDiscard={() => {}} />,
    );

    const dialog = screen.getByRole("dialog", { name: `Черновик: ${NEW_DRAFT.path}` });
    expect(within(dialog).getByText("новый документ")).toBeInTheDocument();
    const added = within(dialog).getByRole("region", { name: "Добавлено" });
    expect(Array.from(added.querySelectorAll(".diff-row"), (row) => Array.from(row.children, (cell) => cell.textContent))).toEqual([
      ["", "1", "+", "# Хранение"],
      ["", "2", "+", ""],
      ["", "3", "+", "Обсуждение хранит приложение."],
    ]);
    expect(within(dialog).queryByRole("region", { name: "Удалено" })).not.toBeInTheDocument();
  });
});
