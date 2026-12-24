import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { ConfirmDialog } from "./ConfirmDialog";

const MESSAGE = "Текущее обсуждение удалится без возврата.";

function renderDialog() {
  const onConfirm = vi.fn();
  const onCancel = vi.fn();
  render(<ConfirmDialog message={MESSAGE} confirmLabel="Удалить" onConfirm={onConfirm} onCancel={onCancel} />);
  return { onConfirm, onCancel, user: userEvent.setup() };
}

describe("ConfirmDialog", () => {
  it("asks «Вы точно уверены?» with what will happen", () => {
    renderDialog();

    const dialog = screen.getByRole("alertdialog", { name: "Вы точно уверены?" });
    expect(dialog).toHaveAccessibleDescription(MESSAGE);
  });

  it("confirms on its confirm button", async () => {
    const { onConfirm, onCancel, user } = renderDialog();

    await user.click(screen.getByRole("button", { name: "Удалить" }));

    expect(onConfirm).toHaveBeenCalledTimes(1);
    expect(onCancel).not.toHaveBeenCalled();
  });

  it("keeps Escape and Tab from the window under it, which would close or take the focus", async () => {
    const heard = vi.fn();
    document.addEventListener("keydown", heard);
    const { onCancel, user } = renderDialog();

    await user.keyboard("{Tab}{Escape}");
    document.removeEventListener("keydown", heard);

    expect(screen.getByRole("button", { name: "Удалить" })).toHaveFocus();
    expect(onCancel).toHaveBeenCalledTimes(1);
    expect(heard).not.toHaveBeenCalled();
  });

  it("cancels on «Отмена» and on Escape, starting with focus on «Отмена»", async () => {
    const { onConfirm, onCancel, user } = renderDialog();

    expect(screen.getByRole("button", { name: "Отмена" })).toHaveFocus();
    await user.click(screen.getByRole("button", { name: "Отмена" }));
    await user.keyboard("{Escape}");

    expect(onCancel).toHaveBeenCalledTimes(2);
    expect(onConfirm).not.toHaveBeenCalled();
  });
});
