import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { ComponentProps } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { Accounts, ChatEntry, Settings } from "./api";
import { ConsentControl, SettingsPopover } from "./SettingsPopover";
import { callsOf, mockWindow } from "./test-backend";

const REAL: Settings = { mode: "normal", notebooklm_path: null, theme: "system" };
const TEST: Settings = { ...REAL, mode: "test" };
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
    tab: "profile",
    onTab: vi.fn(),
    onClose: vi.fn(),
    settings: REAL,
    settingsError: null,
    saving: false,
    onSave: vi.fn(),
    accounts: SIGNED_IN,
    root: "D:\\LivingDocs",
    onPickFolder: vi.fn(),
    onChatsChanged: vi.fn(),
    onChatDeleted: vi.fn(),
    running: null,
    onResetTestProject: vi.fn(async () => {}),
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
  it("is a modal window with a menu of the app's and the project's sections", async () => {
    const { props, user, dialog } = renderPopover();

    expect(dialog).toHaveAttribute("aria-modal", "true");
    const menu = within(dialog).getByRole("tablist", { name: "Разделы настроек" });
    expect(menu).toHaveAttribute("aria-orientation", "vertical");
    expect(within(menu).getAllByRole("tab").map((tab) => tab.textContent)).toEqual([
      "Профиль",
      "Режим",
      "Папка",
      "Разрешения",
      "Архив чатов",
    ]);
    expect(within(menu).getByRole("tab", { name: "Профиль" })).toHaveAttribute("aria-selected", "true");

    await user.click(within(menu).getByRole("tab", { name: "Разрешения" }));

    expect(props.onTab).toHaveBeenCalledWith("consents");
  });

  it("shows only the chosen section under its title", () => {
    const { dialog } = renderPopover({ tab: "mode" });

    const panel = within(dialog).getByRole("tabpanel", { name: "Режим" });
    expect(within(panel).getByRole("heading", { name: "Режим" })).toBeInTheDocument();
    expect(within(panel).getByRole("radiogroup", { name: "Режим" })).toBeInTheDocument();
    expect(within(dialog).queryByRole("list", { name: "Аккаунты" })).not.toBeInTheDocument();
  });

  it("closes on Escape, on «Закрыть» and on a click beside the window", async () => {
    const { props, user, dialog } = renderPopover();

    await user.keyboard("{Escape}");
    await user.click(within(dialog).getByRole("button", { name: "Закрыть" }));
    fireEvent.mouseDown(dialog.parentElement as HTMLElement);
    fireEvent.mouseDown(dialog);

    expect(props.onClose).toHaveBeenCalledTimes(3);
  });

  it("keeps Tab and Shift+Tab inside the window", async () => {
    const outside = document.createElement("button");
    outside.textContent = "За окном";
    document.body.append(outside);
    const { user, dialog } = renderPopover();
    const first = within(dialog).getByRole("tab", { name: "Профиль" });
    const last = within(dialog).getByRole("button", { name: "Закрыть" });
    expect(first).toHaveFocus();

    await user.tab({ shift: true });
    expect(last).toHaveFocus();

    await user.tab();
    expect(first).toHaveFocus();
    outside.remove();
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

    it("has no theme choice: the quick switch beside the profile does that", () => {
      const { dialog } = renderPopover();

      expect(within(dialog).queryByRole("radiogroup", { name: "Тема" })).not.toBeInTheDocument();
      expect(within(dialog).queryByRole("radio")).not.toBeInTheDocument();
      expect(within(dialog).queryByText("Тема")).not.toBeInTheDocument();
    });

    it("saves a mode switch", async () => {
      const { props, user, dialog } = renderPopover({ tab: "mode", settings: TEST });
      expect(within(dialog).getByRole("radio", { name: /Тестовый/ })).toBeChecked();
      expect(within(dialog).queryByLabelText("Путь к notebooklm")).not.toBeInTheDocument();

      await user.click(within(dialog).getByRole("radio", { name: /Обычный/ }));

      expect(props.onSave).toHaveBeenCalledWith(REAL);
    });

    it("says what each mode works with", () => {
      const { dialog } = renderPopover({ tab: "mode" });

      expect(within(dialog).getByRole("radio", { name: /Обычный/ })).toHaveAccessibleName(/Gemini Notebook и Claude Code/);
      expect(within(dialog).getByRole("radio", { name: /Тестовый/ })).toHaveAccessibleName(/ничего не уходит наружу/);
    });

    it("holds the mode while something runs and says what", () => {
      const { dialog } = renderPopover({ tab: "mode", running: "Идёт синхронизация" });

      expect(within(dialog).getByRole("radio", { name: /Обычный/ })).toBeDisabled();
      expect(within(dialog).getByRole("radio", { name: /Тестовый/ })).toBeDisabled();
      expect(within(dialog).getByText(/Идёт синхронизация/)).toBeInTheDocument();
    });

    it("saves the CLI path on blur, not per keystroke", async () => {
      const { props, user, dialog } = renderPopover({ tab: "mode" });

      await user.type(within(dialog).getByLabelText("Путь к notebooklm"), "C:\\venv\\notebooklm.exe");
      expect(props.onSave).not.toHaveBeenCalled();
      await user.tab();

      expect(props.onSave).toHaveBeenCalledWith({ ...REAL, notebooklm_path: "C:\\venv\\notebooklm.exe" });
    });

    it("keeps a typed CLI path when the popover closes with Escape", async () => {
      let close = () => {};
      const { props, rendered, user, dialog } = renderPopover({ tab: "mode", onClose: () => close() });
      close = () => rendered.unmount();

      await user.type(within(dialog).getByLabelText("Путь к notebooklm"), "C:\\venv\\notebooklm.exe");
      await user.keyboard("{Escape}");

      expect(props.onSave).toHaveBeenCalledWith({ ...REAL, notebooklm_path: "C:\\venv\\notebooklm.exe" });
    });

    it("locks the form while settings are being written and shows why a write failed", () => {
      const { dialog } = renderPopover({ tab: "mode", saving: true, settingsError: "Внутренняя ошибка: настройки не сохранены" });

      expect(within(dialog).getByRole("radio", { name: /Тестовый/ })).toBeDisabled();
      expect(within(dialog).getByLabelText("Путь к notebooklm")).toBeDisabled();
      expect(within(dialog).getByText("Внутренняя ошибка: настройки не сохранены")).toBeInTheDocument();
    });

    it("says settings are loading until they arrive", () => {
      const { dialog } = renderPopover({ tab: "mode", settings: null });

      expect(within(dialog).getByText("Загрузка настроек…")).toBeInTheDocument();
      expect(within(dialog).queryByRole("radiogroup", { name: "Режим" })).not.toBeInTheDocument();
    });
  });

  describe("project", () => {
    beforeEach(() => {
      mockWindow({ chats: () => [] });
    });

    it("shows the folder and opens another through the system picker", async () => {
      const { props, user, dialog } = renderPopover({ tab: "folder" });

      expect(within(dialog).getByText("D:\\LivingDocs")).toBeInTheDocument();
      await user.click(within(dialog).getByRole("button", { name: "Открыть другую папку…" }));

      expect(props.onPickFolder).toHaveBeenCalledTimes(1);
    });

    it("in the test mode shows the test project, without another folder to open", () => {
      const { dialog } = renderPopover({ tab: "folder", settings: TEST, root: "C:\\data\\test-project" });

      expect(within(dialog).getByText("Тестовый проект")).toBeInTheDocument();
      expect(within(dialog).getByText("C:\\data\\test-project")).toBeInTheDocument();
      expect(within(dialog).queryByRole("button", { name: "Открыть другую папку…" })).not.toBeInTheDocument();
    });

    it("resets the test project only after «Вы точно уверены?»", async () => {
      const { props, user, dialog } = renderPopover({ tab: "folder", settings: TEST });

      await user.click(within(dialog).getByRole("button", { name: "Сбросить тестовый проект" }));
      const confirm = screen.getByRole("alertdialog");
      expect(confirm).toHaveTextContent("Вы точно уверены?");
      expect(props.onResetTestProject).not.toHaveBeenCalled();
      await user.click(within(confirm).getByRole("button", { name: "Сбросить" }));

      expect(props.onResetTestProject).toHaveBeenCalledTimes(1);
      await waitFor(() => expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument());
    });

    it("shows why a reset failed", async () => {
      const { user, dialog } = renderPopover({
        tab: "folder",
        settings: TEST,
        onResetTestProject: vi.fn(async () => {
          throw { kind: "internal", message: "Внутренняя ошибка: тестовый проект не сброшен: занято" };
        }),
      });

      await user.click(within(dialog).getByRole("button", { name: "Сбросить тестовый проект" }));
      await user.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Сбросить" }));

      expect(await within(dialog).findByText("Внутренняя ошибка: тестовый проект не сброшен: занято")).toBeInTheDocument();
    });

    it("holds the reset while something runs", () => {
      const { dialog } = renderPopover({ tab: "folder", settings: TEST, running: "Генерируется медиа" });

      expect(within(dialog).getByRole("button", { name: "Сбросить тестовый проект" })).toBeDisabled();
      expect(within(dialog).getByText(/Генерируется медиа/)).toBeInTheDocument();
    });

    it("turns either consent on and off by its own switch", async () => {
      const notebookConsent = consent();
      const editModelConsent = consent({ consent: { allowed: false, answered: true, problem: null } });
      const { user, dialog } = renderPopover({ tab: "consents", notebookConsent, editModelConsent });

      const notebook = within(dialog).getByRole("switch", { name: /Gemini Notebook/ });
      const claude = within(dialog).getByRole("switch", { name: /Claude Code/ });
      expect(notebook).toBeChecked();
      expect(claude).not.toBeChecked();
      expect(claude).toHaveAccessibleName(/разметка слоёв.*правки.*лимит подписки/i);

      await user.click(notebook);
      await user.click(claude);

      expect(notebookConsent.change).toHaveBeenCalledWith(false);
      expect(editModelConsent.change).toHaveBeenCalledWith(true);
    });

    it("shows why a consent file could not be read and why saving it failed", () => {
      const problem = "Файл .livingdocs.json не читается: expected value at line 1 — отправка не разрешена";
      const { dialog } = renderPopover({
        tab: "consents",
        notebookConsent: consent({ consent: { allowed: false, answered: true, problem } }),
        editModelConsent: consent({ error: "Внутренняя ошибка: файл занят" }),
      });

      expect(within(dialog).getByText(problem)).toBeInTheDocument();
      expect(within(dialog).getByText("Внутренняя ошибка: файл занят")).toBeInTheDocument();
    });

    it("needs no consent with the fake provider, which sends nothing", () => {
      const { dialog } = renderPopover({ tab: "consents", notebookConsent: null, editModelConsent: null });

      expect(within(dialog).queryByRole("switch")).not.toBeInTheDocument();
      expect(within(dialog).getByText(/Тестовый режим ничего не отправляет/)).toBeInTheDocument();
    });

    describe("archive", () => {
      const ROOT = "D:\\LivingDocs";
      const archivedChat = (id: string, title: string): ChatEntry => ({
        id,
        title,
        created_at: "2026-11-20T09:15:00",
        last_at: "2026-11-20T09:15:00",
        archived: true,
      });

      function archive(initial: ChatEntry[]) {
        let left = initial;
        return mockWindow({
          chats: () => left,
          archive_chat: ({ chat }) => {
            left = left.filter((entry) => entry.id !== chat);
            return null;
          },
          delete_chat: ({ chat }) => {
            left = left.filter((entry) => entry.id !== chat);
            return null;
          },
        });
      }

      const section = (dialog: HTMLElement) => within(dialog).getByRole("region", { name: "Архив чатов" });

      it("lists the project's archived chats, each with «Вернуть» and «Удалить»", async () => {
        const calls = archive([archivedChat("4", "Старый разговор"), archivedChat("5", "Ещё один")]);
        const { dialog } = renderPopover({ tab: "archive" });

        const items = await within(section(dialog)).findAllByRole("listitem");

        expect(items.map((item) => item.textContent)).toEqual([
          expect.stringContaining("Старый разговор"),
          expect.stringContaining("Ещё один"),
        ]);
        expect(within(items[0]).getByRole("button", { name: "Вернуть «Старый разговор»" })).toBeInTheDocument();
        expect(within(items[0]).getByRole("button", { name: "Удалить «Старый разговор»" })).toBeInTheDocument();
        expect(callsOf(calls, "chats")).toEqual([{ root: ROOT, text: "", archived: true }]);
      });

      it("says the archive is empty", async () => {
        archive([]);
        const { dialog } = renderPopover({ tab: "archive" });

        expect(await within(section(dialog)).findByText("Архив пуст")).toBeInTheDocument();
      });

      it("brings a chat back and tells the window to read its list again", async () => {
        const calls = archive([archivedChat("4", "Старый разговор")]);
        const { props, user, dialog } = renderPopover({ tab: "archive" });

        await user.click(await within(dialog).findByRole("button", { name: "Вернуть «Старый разговор»" }));

        await waitFor(() => expect(callsOf(calls, "archive_chat")).toEqual([{ root: ROOT, chat: "4", archived: false }]));
        await waitFor(() => expect(props.onChatsChanged).toHaveBeenCalled());
        expect(await within(section(dialog)).findByText("Архив пуст")).toBeInTheDocument();
      });

      it("deletes an archived chat only after «Вы точно уверены?», and Escape there keeps the settings open", async () => {
        const calls = archive([archivedChat("4", "Старый разговор")]);
        const { props, user, dialog } = renderPopover({ tab: "archive" });

        await user.click(await within(dialog).findByRole("button", { name: "Удалить «Старый разговор»" }));
        expect(screen.getByRole("alertdialog", { name: "Вы точно уверены?" })).toHaveTextContent("«Старый разговор»");
        await user.keyboard("{Escape}");

        expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument();
        expect(props.onClose).not.toHaveBeenCalled();
        expect(callsOf(calls, "delete_chat")).toEqual([]);

        await user.click(screen.getByRole("button", { name: "Удалить «Старый разговор»" }));
        await user.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Удалить" }));

        await waitFor(() => expect(callsOf(calls, "delete_chat")).toEqual([{ root: ROOT, chat: "4" }]));
        await waitFor(() => expect(props.onChatDeleted).toHaveBeenCalledWith("4"));
        expect(props.onChatsChanged).toHaveBeenCalled();
        expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument();
      });

      it("shows why the archive could not be read", async () => {
        mockWindow({
          chats: () => {
            throw new Error("Файл чатов занят");
          },
        });
        const { dialog } = renderPopover({ tab: "archive" });

        expect(await within(dialog).findByRole("alert")).toHaveTextContent("Файл чатов занят");
      });
    });
  });
});
