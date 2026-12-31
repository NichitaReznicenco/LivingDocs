import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import type { DocumentDraft } from "./api";
import { DocStep, DocWindow, Draftable } from "./DocWindow";

const ARCHITECTURE = "docs/architecture.md";
const REQUEST = "docs/client/features/F-003-payment.md";
const LISTED: Draftable = {
  state: "listed",
  paths: ["docs/adr/0001-core.md", "docs/adr/0009-draft.md", ARCHITECTURE, REQUEST, "docs/specs/orders.md"],
};
const CHOOSING: DocStep = { state: "choosing", path: "", failure: null };

function open(props: Partial<Parameters<typeof DocWindow>[0]> = {}) {
  const onDraft = vi.fn();
  const onClose = vi.fn();
  const user = userEvent.setup();
  render(<DocWindow step={CHOOSING} draftable={LISTED} mentioned={[]} onDraft={onDraft} onClose={onClose} {...props} />);
  return { user, onDraft, onClose, view: screen.getByRole("dialog") };
}

describe("«Док» after a refused try", () => {
  it("tells why above the choice, where it is seen without scrolling", () => {
    open({ step: { state: "choosing", path: "", failure: "Блокнот недоступен" } });

    const choice = screen.getByRole("radiogroup", { name: "Что сделать" });
    expect(screen.getByRole("alert").compareDocumentPosition(choice)).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
  });
});

const draftButton = () => screen.getByRole("button", { name: "Оформить" });
const pathField = () => screen.getByRole("textbox", { name: "Путь документа" });
const kindOf = (name: string) => within(screen.getByRole("radiogroup", { name: "Вид документа" })).getByRole("radio", { name });
const documentsIn = (group: string) =>
  within(screen.getByRole("radiogroup", { name: group }))
    .getAllByRole("radio")
    .map((one) => one.getAttribute("aria-label"));

describe("«Док»: choosing a document (С6)", () => {
  it("offers to rewrite a document, those the chat speaks of first (С6б)", async () => {
    const { user, onDraft, view } = open({ mentioned: ["src/discount.ts", ARCHITECTURE] });

    expect(view).toHaveAccessibleName("Документ из этого чата");
    expect(view).toHaveAttribute("aria-modal", "true");
    expect(screen.getByRole("radio", { name: "Обновить существующий" })).toBeChecked();
    expect(documentsIn("Упоминались в этом чате")).toEqual([ARCHITECTURE]);
    expect(documentsIn("Остальные")).toEqual(["docs/adr/0001-core.md", "docs/adr/0009-draft.md", REQUEST, "docs/specs/orders.md"]);
    expect(draftButton()).toBeDisabled();

    await user.click(screen.getByRole("radio", { name: ARCHITECTURE }));
    await user.click(draftButton());
    expect(onDraft).toHaveBeenCalledWith(ARCHITECTURE);
  });

  it("names the only list «Документы проекта» when the chat speaks of none", () => {
    open();

    expect(documentsIn("Документы проекта")).toHaveLength(5);
    expect(screen.queryByRole("radiogroup", { name: "Упоминались в этом чате" })).not.toBeInTheDocument();
  });

  it("puts the folder and the next number of a new document by its kind, and keeps the name typed (С6в)", async () => {
    const { user, onDraft } = open();
    await user.click(screen.getByRole("radio", { name: "Создать новый" }));

    expect(pathField()).toHaveValue("docs/adr/0010-");
    expect(draftButton()).toBeDisabled();
    await user.type(pathField(), "discount");
    expect(screen.getByText("Файл: docs/adr/0010-discount.md")).toBeInTheDocument();
    await user.click(kindOf("Заявка"));
    expect(pathField()).toHaveValue("docs/client/features/F-004-discount");
    await user.click(kindOf("Спецификация"));
    expect(pathField()).toHaveValue("docs/specs/discount");
    await user.click(kindOf("Другой"));
    expect(pathField()).toHaveValue("docs/discount");

    await user.click(draftButton());
    expect(onDraft).toHaveBeenCalledWith("docs/discount.md");
  });

  it("lets the path of a new document be put right by hand (С6в)", async () => {
    const { user, onDraft } = open();
    await user.click(screen.getByRole("radio", { name: "Создать новый" }));

    await user.clear(pathField());
    expect(draftButton()).toBeDisabled();
    await user.type(pathField(), "docs/issues/100-discount.md{Enter}");

    expect(onDraft).toHaveBeenCalledWith("docs/issues/100-discount.md");
  });

  it("starts with a new document in a project without any, numbered from 1", () => {
    open({ draftable: { state: "listed", paths: [] } });

    expect(screen.getByRole("radio", { name: "Создать новый" })).toBeChecked();
    expect(screen.getByRole("radio", { name: "Обновить существующий" })).toBeDisabled();
    expect(pathField()).toHaveValue("docs/adr/0001-");
  });

  it("starts from the path of the last try and says why it was refused", () => {
    open({ step: { state: "choosing", path: REQUEST, failure: "Блокнот недоступен" } });
    expect(screen.getByRole("radio", { name: REQUEST })).toBeChecked();
    expect(screen.getByRole("alert")).toHaveTextContent("Блокнот недоступен");
    expect(draftButton()).toBeEnabled();
  });

  it("starts from the path of a new document tried before", () => {
    open({ step: { state: "choosing", path: "docs/adr/0010-discount.md", failure: null } });

    expect(screen.getByRole("radio", { name: "Создать новый" })).toBeChecked();
    expect(pathField()).toHaveValue("docs/adr/0010-discount.md");
  });

  it("holds the name of a new document until the project's documents, and so its number, are known", async () => {
    const { user } = open({ draftable: { state: "loading" } });

    expect(screen.getByRole("status")).toHaveTextContent("Ищу документы проекта…");
    await user.click(screen.getByRole("radio", { name: "Создать новый" }));
    expect(pathField()).toBeDisabled();
  });

  it("says why the documents could not be listed, and then offers a folder without a number", async () => {
    const { user } = open({ draftable: { state: "failed", message: "манифест повреждён" } });

    expect(screen.getByRole("alert")).toHaveTextContent("Список документов не получен: манифест повреждён");
    await user.click(screen.getByRole("radio", { name: "Создать новый" }));
    expect(pathField()).toHaveValue("docs/adr/");
    await user.click(kindOf("Заявка"));
    expect(pathField()).toHaveValue("docs/client/features/");
  });

  it("closes on Esc, «×», «Отмена» and a click beside it", async () => {
    const { user, onClose, view } = open();

    await user.keyboard("{Escape}");
    await user.click(within(view).getByRole("button", { name: "Закрыть" }));
    await user.click(within(view).getByRole("button", { name: "Отмена" }));
    await user.click(view.parentElement!);

    expect(onClose).toHaveBeenCalledTimes(4);
  });
});

describe("«Док»: the notebook at work and its draft", () => {
  it("says what the notebook does and that the window may be closed meanwhile (С6а)", async () => {
    const onStop = vi.fn();
    const { user, view, onClose } = open({ step: { state: "drafting", path: ARCHITECTURE, wait: "Блокнот пишет раздел 2 из 5…", onStop } });

    expect(within(view).getByRole("status")).toHaveTextContent("Блокнот пишет раздел 2 из 5…");
    expect(view).toHaveTextContent("Окно можно закрыть: работа продолжится");
    await user.click(within(view).getByRole("button", { name: "Свернуть" }));
    expect(onClose).toHaveBeenCalledTimes(1);
    expect(onStop).not.toHaveBeenCalled();
    await user.click(within(view).getByRole("button", { name: "Остановить" }));
    expect(onStop).toHaveBeenCalledTimes(1);
  });

  it("shows a new document as all added, its lines numbered from 1 (С4а)", () => {
    const draft: DocumentDraft = {
      path: "docs/adr/0002-store.md",
      text: "# Хранение\n\nОбсуждение хранит приложение.\n",
      base_hash: null,
      diff: [{ kind: "added", old_start: 1, new_start: 1, lines: ["# Хранение", "", "Обсуждение хранит приложение."] }],
      warnings: [],
    };
    const { view } = open({ step: { state: "draft", draft, writing: false, failure: null, onWrite: () => {}, onRework: () => {} } });

    expect(view).toHaveAccessibleName(`Черновик: ${draft.path}`);
    expect(within(view).getByRole("button", { name: "Записать" })).toHaveFocus();
    expect(within(view).getByText("новый документ")).toBeInTheDocument();
    const added = within(view).getByRole("region", { name: "Добавлено" });
    expect(Array.from(added.querySelectorAll(".diff-row"), (row) => Array.from(row.children, (cell) => cell.textContent))).toEqual([
      ["", "1", "+", "# Хранение"],
      ["", "2", "+", ""],
      ["", "3", "+", "Обсуждение хранит приложение."],
    ]);
    expect(within(view).queryByRole("region", { name: "Удалено" })).not.toBeInTheDocument();
  });
});
