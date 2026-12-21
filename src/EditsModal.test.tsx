import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import type { Edit, EditProposal, EditsWritten } from "./api";
import { EditsModal } from "./EditsModal";

const STORE = "docs/specs/store.md";

const FIT: Edit = {
  number: 1,
  path: STORE,
  layer: "tech_docs",
  old_text: "Черновик пишет блокнот.",
  new_text: "Черновик пишет блокнот по тексту с диска.",
  rationale: "Договорились, что черновик пишется по тексту с диска",
  remark: 2,
  diff: [
    { kind: "unchanged", old_start: 2, new_start: 2, lines: ["", "Обсуждение хранит приложение."] },
    { kind: "removed", old_start: 4, new_start: 4, lines: ["Черновик пишет блокнот."] },
    { kind: "added", old_start: 5, new_start: 4, lines: ["Черновик пишет блокнот по тексту с диска."] },
    { kind: "unchanged", old_start: 5, new_start: 5, lines: ["Повтор.", "Повтор."] },
  ],
  overlaps: [],
  state: "fit",
};
const ALTERNATIVE: Edit = {
  ...FIT,
  number: 2,
  new_text: "Черновик пишет ядро.",
  rationale: "Другой вариант той же договорённости",
  diff: [
    { kind: "removed", old_start: 4, new_start: 4, lines: ["Черновик пишет блокнот."] },
    { kind: "added", old_start: 5, new_start: 4, lines: ["Черновик пишет ядро."] },
  ],
  overlaps: [1],
};
const CLIENT: Edit = {
  ...FIT,
  number: 3,
  path: "docs/client/F-001.md",
  layer: "client",
  old_text: "REQ-001. Документ пишется по итогам обсуждения.",
  new_text: "REQ-001. Документ пишется после подтверждения.",
  rationale: "Договорились писать документ после подтверждения",
  remark: 4,
  diff: [
    { kind: "removed", old_start: 3, new_start: 3, lines: ["REQ-001. Документ пишется по итогам обсуждения."] },
    { kind: "added", old_start: 4, new_start: 3, lines: ["REQ-001. Документ пишется после подтверждения."] },
  ],
};
const STALE: Edit = {
  ...FIT,
  number: 4,
  old_text: "Этой строки нет.",
  new_text: "Иначе.",
  diff: [
    { kind: "removed", old_start: 1, new_start: 1, lines: ["Этой строки нет."] },
    { kind: "added", old_start: 2, new_start: 1, lines: ["Иначе."] },
  ],
  state: "stale",
  reason: "прежнего фрагмента нет в файле — файл изменился или модель ошиблась",
};
const PROPOSAL: EditProposal = {
  edits: [FIT, { ...ALTERNATIVE, overlaps: [1] }, CLIENT, STALE],
  file_hashes: { [STORE]: "ab12", "docs/client/F-001.md": "cd34" },
  warnings: [],
};
const PROPOSAL_WITH_OVERLAP: EditProposal = {
  ...PROPOSAL,
  edits: [{ ...FIT, overlaps: [2] }, ...PROPOSAL.edits.slice(1)],
};
const WRITTEN: EditsWritten = {
  edits: [
    { number: 1, outcome: "written" },
    { number: 2, outcome: "undecided" },
    { number: 3, outcome: "rejected" },
    { number: 4, outcome: "dropped", reason: "прежнего фрагмента нет в файле — файл изменился или модель ошиблась" },
  ],
  counts: { proposed: 4, written: 1, rejected: 1, dropped: 1 },
  summary: "Итог правок: предложено 4, записано 1, отклонено 1, отпало 1. Изменены файлы: `docs/specs/store.md`.",
  warnings: [],
};

function renderModal(proposal: EditProposal = PROPOSAL_WITH_OVERLAP, onWrite = vi.fn(async () => WRITTEN)) {
  const user = userEvent.setup();
  render(<EditsModal proposal={proposal} onWrite={onWrite} onClose={() => {}} />);
  return { user, onWrite, dialog: screen.getByRole("dialog", { name: "Предложенные правки" }) };
}

const item = (number: number) => screen.getAllByRole("listitem")[number - 1];
const decision = (number: number) => within(item(number)).getByRole("group", { name: `Решение по правке ${number}` });
const button = (number: number, name: string) => within(decision(number)).getByRole("button", { name });

/** Each row of a comparison: the line's number before, after, its sign and its text. */
function rows(region: HTMLElement): string[][] {
  return Array.from(region.querySelectorAll(".diff-row"), (row) =>
    Array.from(row.children, (cell) => cell.textContent ?? ""),
  );
}

describe("EditsModal", () => {
  it("compares an edit in one column, each line with its number before and after and its sign (С4)", () => {
    renderModal();

    const first = item(1);
    expect(rows(within(first).getByRole("region", { name: "Удалено" }))).toEqual([["4", "", "−", "Черновик пишет блокнот."]]);
    expect(rows(within(first).getByRole("region", { name: "Добавлено" }))).toEqual([
      ["", "4", "+", "Черновик пишет блокнот по тексту с диска."],
    ]);
    const [above, below] = within(first)
      .getAllByText("без изменений · 2 строки")
      .map((summary) => summary.closest("details") as HTMLElement);
    expect(above).not.toHaveAttribute("open");
    expect(rows(above)).toEqual([
      ["2", "2", " ", ""],
      ["3", "3", " ", "Обсуждение хранит приложение."],
    ]);
    expect(rows(below)).toEqual([
      ["5", "5", " ", "Повтор."],
      ["6", "6", " ", "Повтор."],
    ]);
  });

  it("lights the words a changed line changes (С4)", () => {
    renderModal();

    const added = within(item(1)).getByRole("region", { name: "Добавлено" });
    expect(Array.from(added.querySelectorAll("ins"), (word) => word.textContent)).toEqual([" по тексту с диска"]);
    expect(within(item(1)).getByRole("region", { name: "Удалено" }).querySelector("del")).toBeNull();
    const removed = within(item(3)).getByRole("region", { name: "Удалено" });
    expect(Array.from(removed.querySelectorAll("del"), (word) => word.textContent)).toEqual(["по итогам обсуждения"]);
  });

  it("shows a stale edit's lines without numbers, which count in its fragment, not in the file", () => {
    renderModal();

    expect(rows(within(item(4)).getByRole("region", { name: "Удалено" }))).toEqual([["−", "Этой строки нет."]]);
    expect(within(item(4)).queryByRole("group", { name: "Решение по правке 4" })).not.toBeInTheDocument();
  });

  it("decides an edit with a pair of buttons under its rationale, and a second press takes the decision back (С4, С8)", async () => {
    const { user, dialog } = renderModal();
    expect(within(item(1)).getByText(/Договорились, что черновик/)).toHaveTextContent(
      "Договорились, что черновик пишется по тексту с диска · реплика 2",
    );
    expect(button(1, "Принять")).toHaveAttribute("aria-pressed", "false");
    expect(button(1, "Отклонить")).toHaveAttribute("aria-pressed", "false");
    expect(within(dialog).getByText("Принято 0 из 3 · отклонено 0")).toBeInTheDocument();

    await user.click(button(1, "Принять"));

    expect(button(1, "Принята")).toHaveAttribute("aria-pressed", "true");
    expect(button(1, "Отклонить")).toHaveAttribute("aria-pressed", "false");
    expect(item(1)).toHaveClass("edit--accepted");
    expect(within(dialog).getByText("Принято 1 из 3 · отклонено 0")).toBeInTheDocument();

    await user.click(button(1, "Отклонить"));

    expect(button(1, "Отклонена")).toHaveAttribute("aria-pressed", "true");
    expect(button(1, "Принять")).toHaveAttribute("aria-pressed", "false");
    expect(item(1)).toHaveClass("edit--rejected");
    expect(within(dialog).getByText("Принято 0 из 3 · отклонено 1")).toBeInTheDocument();

    await user.click(button(1, "Отклонена"));

    expect(button(1, "Отклонить")).toHaveAttribute("aria-pressed", "false");
    expect(button(1, "Принять")).toHaveAttribute("aria-pressed", "false");
    expect(item(1)).not.toHaveClass("edit--rejected");
    expect(within(dialog).getByText("Принято 0 из 3 · отклонено 0")).toBeInTheDocument();
  });

  it("dims the buttons of an edit overlapping an accepted one and says which (С4б)", async () => {
    const { user } = renderModal();

    await user.click(button(1, "Принять"));

    expect(button(2, "Принять")).toBeDisabled();
    expect(button(2, "Отклонить")).toBeDisabled();
    expect(within(item(2)).getByText("Пересекается с правкой 1")).toBeInTheDocument();
    expect(button(3, "Принять")).toBeEnabled();
  });

  it("accepts every fit edit in order on «Принять все», skipping one that overlaps an accepted edit (С8)", async () => {
    const { user, dialog } = renderModal();
    await user.click(button(3, "Отклонить"));

    await user.click(within(dialog).getByRole("button", { name: "Принять все" }));

    expect(button(1, "Принята")).toHaveAttribute("aria-pressed", "true");
    expect(button(2, "Принять")).toHaveAttribute("aria-pressed", "false");
    expect(button(2, "Принять")).toBeDisabled();
    expect(button(3, "Принята")).toHaveAttribute("aria-pressed", "true");
    expect(within(dialog).getByText("Принято 2 из 3 · отклонено 0")).toBeInTheDocument();
  });

  it("hands the numbers accepted and rejected to the write, then shows what became of each edit instead of the buttons (С9)", async () => {
    const { user, dialog, onWrite } = renderModal();
    await user.click(button(1, "Принять"));
    await user.click(button(3, "Отклонить"));

    await user.click(within(dialog).getByRole("button", { name: "Записать принятые" }));

    expect(onWrite).toHaveBeenCalledWith([1], [3]);
    expect(await within(dialog).findByText(WRITTEN.summary)).toBeInTheDocument();
    expect(within(dialog).queryByRole("group", { name: /^Решение по правке/ })).not.toBeInTheDocument();
    expect(within(dialog).queryByRole("button", { name: "Принять все" })).not.toBeInTheDocument();
    expect(within(item(1)).getByText("Записана")).toBeInTheDocument();
    expect(within(item(2)).getByText("Без решения")).toBeInTheDocument();
    expect(within(item(3)).getByText("Отклонена")).toBeInTheDocument();
    expect(within(item(4)).getByText(/^Отпала:/)).toBeInTheDocument();
    expect(within(dialog).getByText("Принято 1 из 3 · отклонено 1")).toBeInTheDocument();
  });
});
