import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { ComponentProps } from "react";
import { describe, expect, it, vi } from "vitest";

import type { Accounts, Settings } from "./api";
import { ConsentControl, SettingsPopover } from "./SettingsPopover";

const REAL: Settings = { provider: "notebooklm", notebooklm_path: null, theme: "system" };
const SIGNED_IN: Accounts = {
  notebook: { state: "known", email: "me@example.com" },
  claude_code: { state: "found", version: "2.1.3" },
};

function consent(overrides: Partial<ConsentControl> = {}): ConsentControl {
  return {
    consent: { allowed: true, answered: true, problem: null },
    saving: false,
    error: null,
    change: vi.fn(),
    ...overrides,
  };
}

type Props = ComponentProps<typeof SettingsPopover>;

function renderPopover(overrides: Partial<Props> = {}) {
  const props: Props = {
    tab: "app",
    onTab: vi.fn(),
    onClose: vi.fn(),
    settings: REAL,
    settingsError: null,
    saving: false,
    onSave: vi.fn(),
    accounts: SIGNED_IN,
    root: "D:\\LivingDocs",
    onPickFolder: vi.fn(),
    notebookConsent: consent(),
    editModelConsent: consent(),
    ...overrides,
  };
  const rendered = render(<SettingsPopover {...props} />);
  return {
    props,
    rendered,
    user: userEvent.setup(),
    dialog: screen.getByRole("dialog", { name: "Профиль и настройки" }),
  };
}

describe("SettingsPopover", () => {
  it("has the app and project tabs and switches between them", async () => {
    const { props, user, dialog } = renderPopover();

    expect(within(dialog).getByRole("tab", { name: "Приложение" })).toHaveAttribute("aria-selected", "true");
    await user.click(within(dialog).getByRole("tab", { name: "Проект" }));

    expect(props.onTab).toHaveBeenCalledWith("project");
  });

  it("closes on Escape", async () => {
    const { props, user } = renderPopover();

    await user.keyboard("{Escape}");

    expect(props.onClose).toHaveBeenCalled();
  });

  describe("app", () => {
    it("shows the accounts read-only: the notebook's email and the Claude Code version", () => {
      const { dialog } = renderPopover();

      const accounts = within(dialog).getByRole("list", { name: "Аккаунты" });
      expect(within(accounts).getByText("me@example.com")).toBeInTheDocument();
      expect(within(accounts).getByText("версия 2.1.3")).toBeInTheDocument();
      expect(within(accounts).queryByRole("button")).not.toBeInTheDocument();
      expect(within(accounts).queryByRole("textbox")).not.toBeInTheDocument();
    });

    it("says how to log in when neither account is there", () => {
      const { dialog } = renderPopover({
        accounts: { notebook: { state: "unknown" }, claude_code: { state: "missing" } },
      });

      const [notebook, claude] = within(within(dialog).getByRole("list", { name: "Аккаунты" })).getAllByRole("listitem");
      expect(notebook).toHaveTextContent("вход не выполнен");
      expect(within(notebook).getByText("notebooklm login --browser chrome")).toBeInTheDocument();
      expect(claude).toHaveTextContent("не найден");
      expect(within(claude).getByText("claude")).toBeInTheDocument();
      expect(within(claude).getByText("/login")).toBeInTheDocument();
    });

    it("offers three themes and saves the picked one", async () => {
      const { props, user, dialog } = renderPopover();

      const themes = within(dialog).getByRole("radiogroup", { name: "Тема" });
      expect(within(themes).getAllByRole("radio").map((radio) => radio.textContent)).toEqual([
        "Система",
        "Светлая",
        "Тёмная",
      ]);
      expect(within(themes).getByRole("radio", { name: "Система" })).toBeChecked();
      await user.click(within(themes).getByRole("radio", { name: "Тёмная" }));

      expect(props.onSave).toHaveBeenCalledWith({ ...REAL, theme: "dark" });
    });

    it("saves a provider switch", async () => {
      const { props, user, dialog } = renderPopover({ settings: { ...REAL, provider: "fake" } });
      expect(within(dialog).queryByLabelText("Путь к notebooklm")).not.toBeInTheDocument();

      await user.selectOptions(within(dialog).getByRole("combobox", { name: "Провайдер" }), "notebooklm");

      expect(props.onSave).toHaveBeenCalledWith({ ...REAL });
    });

    it("saves the CLI path on blur, not per keystroke", async () => {
      const { props, user, dialog } = renderPopover();

      await user.type(within(dialog).getByLabelText("Путь к notebooklm"), "C:\\venv\\notebooklm.exe");
      expect(props.onSave).not.toHaveBeenCalled();
      await user.tab();

      expect(props.onSave).toHaveBeenCalledWith({ ...REAL, notebooklm_path: "C:\\venv\\notebooklm.exe" });
    });

    it("keeps a typed CLI path when the popover closes with Escape", async () => {
      let close = () => {};
      const { props, rendered, user, dialog } = renderPopover({ onClose: () => close() });
      close = () => rendered.unmount();

      await user.type(within(dialog).getByLabelText("Путь к notebooklm"), "C:\\venv\\notebooklm.exe");
      await user.keyboard("{Escape}");

      expect(props.onSave).toHaveBeenCalledWith({ ...REAL, notebooklm_path: "C:\\venv\\notebooklm.exe" });
    });

    it("locks the form while settings are being written and shows why a write failed", () => {
      const { dialog } = renderPopover({ saving: true, settingsError: "Внутренняя ошибка: настройки не сохранены" });

      expect(within(dialog).getByRole("combobox", { name: "Провайдер" })).toBeDisabled();
      expect(within(dialog).getByLabelText("Путь к notebooklm")).toBeDisabled();
      expect(within(dialog).getByText("Внутренняя ошибка: настройки не сохранены")).toBeInTheDocument();
    });

    it("says settings are loading until they arrive", () => {
      const { dialog } = renderPopover({ settings: null });

      expect(within(dialog).getByText("Загрузка настроек…")).toBeInTheDocument();
      expect(within(dialog).queryByRole("combobox", { name: "Провайдер" })).not.toBeInTheDocument();
    });
  });

  describe("project", () => {
    it("shows the folder and opens another through the system picker", async () => {
      const { props, user, dialog } = renderPopover({ tab: "project" });

      expect(within(dialog).getByText("D:\\LivingDocs")).toBeInTheDocument();
      await user.click(within(dialog).getByRole("button", { name: "Открыть другую папку…" }));

      expect(props.onPickFolder).toHaveBeenCalledTimes(1);
    });

    it("turns either consent on and off by its own switch", async () => {
      const notebookConsent = consent();
      const editModelConsent = consent({ consent: { allowed: false, answered: true, problem: null } });
      const { user, dialog } = renderPopover({ tab: "project", notebookConsent, editModelConsent });

      const notebook = within(dialog).getByRole("switch", { name: /Gemini Notebook/ });
      const claude = within(dialog).getByRole("switch", { name: /Claude Code/ });
      expect(notebook).toBeChecked();
      expect(claude).not.toBeChecked();

      await user.click(notebook);
      await user.click(claude);

      expect(notebookConsent.change).toHaveBeenCalledWith(false);
      expect(editModelConsent.change).toHaveBeenCalledWith(true);
    });

    it("shows why a consent file could not be read and why saving it failed", () => {
      const problem = "Файл .livingdocs.json не читается: expected value at line 1 — отправка не разрешена";
      const { dialog } = renderPopover({
        tab: "project",
        notebookConsent: consent({ consent: { allowed: false, answered: true, problem } }),
        editModelConsent: consent({ error: "Внутренняя ошибка: файл занят" }),
      });

      expect(within(dialog).getByText(problem)).toBeInTheDocument();
      expect(within(dialog).getByText("Внутренняя ошибка: файл занят")).toBeInTheDocument();
    });

    it("needs no consent with the fake provider, which sends nothing", () => {
      const { dialog } = renderPopover({ tab: "project", notebookConsent: null, editModelConsent: null });

      expect(within(dialog).queryByRole("switch")).not.toBeInTheDocument();
      expect(within(dialog).getByText(/Фейковый провайдер ничего не отправляет/)).toBeInTheDocument();
    });
  });
});
