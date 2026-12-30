import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { ComponentProps } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { Accounts, ChatEntry, FileLayer, FileMark, KnowledgeStatus, LayersMarking, Settings } from "./api";
import { ConsentControl, SettingsPopover } from "./SettingsPopover";
import { FRESH, callsOf, mockWindow } from "./test-backend";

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
    knowledge: null,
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
      "Слои",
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

  it.each([
    ["profile", "Кто подключён к приложению и как оно выглядит."],
    ["mode", "С чем работает приложение: с вашими проектами или со встроенным примером."],
    ["folder", "Проект, который открыт сейчас."],
    [
      "layers",
      "Слой говорит, чьё это слово: заказчика, команды или кода. «Сверка» ищет, где они расходятся. Файлы раскладывает Claude Code, вы правите, если он ошибся.",
    ],
    ["consents", "Куда можно отправлять файлы этого проекта. Пока разрешения нет, они остаются на этом компьютере."],
    ["archive", "Чаты, убранные из списка. Их можно вернуть или удалить навсегда."],
  ] as const)("says under the title what the section «%s» is for", async (tab, about) => {
    mockWindow();
    const { dialog } = renderPopover({ tab });

    expect(await within(dialog).findByText(about)).toBeVisible();
    expect(within(dialog).getByRole("tabpanel")).toHaveAccessibleDescription(about);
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
    const last = within(dialog).getByRole("radio", { name: "Как в системе" });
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

    it("chooses the theme in the profile: light, dark or the system's", async () => {
      const { props, user, dialog } = renderPopover();
      const themes = within(dialog).getByRole("radiogroup", { name: "Тема" });
      expect(within(themes).getAllByRole("radio").map((theme) => theme.textContent)).toEqual(["Светлая", "Тёмная", "Как в системе"]);
      expect(within(themes).getByRole("radio", { name: "Как в системе" })).toBeChecked();

      await user.click(within(themes).getByRole("radio", { name: "Тёмная" }));

      expect(props.onSave).toHaveBeenCalledWith({ ...REAL, theme: "dark" });
    });

    it("holds the theme while settings are read or saved", () => {
      const { dialog, rendered, props } = renderPopover({ saving: true });
      expect(within(dialog).getByRole("radio", { name: "Тёмная" })).toBeDisabled();

      rendered.rerender(<SettingsPopover {...props} saving={false} settings={null} settingsError="Настройки не прочитаны" />);

      expect(within(dialog).queryByRole("radiogroup", { name: "Тема" })).toBeNull();
      expect(within(dialog).getByText("Настройки не прочитаны")).toBeInTheDocument();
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

    it("shows the open project as a card of the normal mode and opens another through the system picker (С1)", async () => {
      const { props, user, dialog } = renderPopover({ tab: "folder" });

      const card = within(dialog).getByRole("region", { name: "LivingDocs" });
      expect(within(card).getByText("обычный режим")).toBeInTheDocument();
      expect(within(card).getByText("D:\\LivingDocs")).toBeInTheDocument();
      await user.click(within(card).getByRole("button", { name: "Открыть другую папку…" }));

      expect(props.onPickFolder).toHaveBeenCalledTimes(1);
    });

    it("offers to open a folder when none is open (С1б)", async () => {
      const { props, user, dialog } = renderPopover({ tab: "folder", root: "" });

      const card = within(dialog).getByRole("region", { name: "Папка не выбрана" });
      expect(within(card).queryByText(/^[A-Z]:\\/)).not.toBeInTheDocument();
      await user.click(within(card).getByRole("button", { name: "Открыть папку…" }));

      expect(props.onPickFolder).toHaveBeenCalledTimes(1);
    });

    it("in the test mode says the test project is open and leads to an own folder (С2)", async () => {
      const onOpenOwnFolder = vi.fn();
      const { props, user, dialog } = renderPopover({ tab: "folder", settings: TEST, root: "C:\\data\\test-project", onOpenOwnFolder });

      const card = within(dialog).getByRole("region", { name: "Тестовый проект" });
      expect(within(card).getByText("тестовый режим")).toBeInTheDocument();
      expect(within(card).getByText("C:\\data\\test-project")).toBeInTheDocument();
      expect(within(card).getByText(/ничего не уходит наружу/)).toBeInTheDocument();
      expect(within(card).queryByRole("button", { name: "Открыть другую папку…" })).not.toBeInTheDocument();
      await user.click(within(card).getByRole("button", { name: "Открыть свою папку…" }));

      expect(onOpenOwnFolder).toHaveBeenCalledTimes(1);
      expect(props.onPickFolder).not.toHaveBeenCalled();
      expect(props.onSave).not.toHaveBeenCalled();
    });

    it("says on the card why the mode was not changed for an own folder", () => {
      const { dialog } = renderPopover({ tab: "folder", settings: TEST, settingsError: "Внутренняя ошибка: настройки не сохранены" });

      const card = within(dialog).getByRole("region", { name: "Тестовый проект" });
      expect(within(card).getByRole("alert")).toHaveTextContent("Внутренняя ошибка: настройки не сохранены");
    });

    it("holds the change of folder while the settings are written", () => {
      const { dialog } = renderPopover({ tab: "folder", settings: TEST, saving: true });

      expect(within(dialog).getByRole("button", { name: "Открыть свою папку…" })).toBeDisabled();
    });

    it("holds the change of folder while the test project is reset", async () => {
      const { user, dialog } = renderPopover({ tab: "folder", settings: TEST, onResetTestProject: () => new Promise<void>(() => {}) });

      await user.click(within(dialog).getByRole("button", { name: "Сбросить тестовый проект" }));
      await user.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Сбросить" }));

      expect(within(dialog).getByRole("button", { name: "Открыть свою папку…" })).toBeDisabled();
    });

    it("shows no card, so no mode and no folder to open, until the settings are read", () => {
      const { dialog } = renderPopover({ tab: "folder", settings: null });

      expect(within(dialog).queryByRole("region")).not.toBeInTheDocument();
      expect(within(dialog).queryByRole("button", { name: /папку/ })).not.toBeInTheDocument();
      expect(within(dialog).getByText("Загрузка настроек…")).toBeInTheDocument();
    });

    it("holds the change of folder while something runs, in either mode (С2б)", () => {
      const { dialog, rendered } = renderPopover({ tab: "folder", settings: TEST, running: "Генерируется медиа" });

      expect(within(dialog).getByRole("button", { name: "Открыть свою папку…" })).toBeDisabled();
      expect(within(dialog).getByText("Генерируется медиа — сменить папку можно после неё")).toBeInTheDocument();
      rendered.unmount();

      const normal = renderPopover({ tab: "folder", running: "Синхронизация" });
      expect(within(normal.dialog).getByRole("button", { name: "Открыть другую папку…" })).toBeDisabled();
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

  describe("«Слои»", () => {
    const FILES: FileMark[] = [
      { path: "notes/new.md", layer: null, by: null },
      { path: "docs/plan.md", layer: "docs", by: "claude_code" },
      { path: "docs/tz.md", layer: "client", by: "person" },
      { path: "letters/brief.pdf", layer: "client", by: "claude_code" },
      { path: "LICENSE.md", layer: "none", by: "folder" },
    ];
    const knowledge = (layers?: LayersMarking, state: KnowledgeStatus["state"] = "fresh"): KnowledgeStatus => ({
      ...FRESH,
      state,
      layers,
    });

    /** The layers as the backend answers once the person has marked `paths`. */
    const marked = (files: FileMark[], paths: unknown, layer: unknown) =>
      files.map((file): FileMark => ((paths as string[]).includes(file.path) ? { path: file.path, layer: layer as FileLayer, by: "person" } : file));

    async function openLayers(overrides: Partial<Props> = {}, files: FileMark[] = FILES) {
      let kept = files;
      const calls = mockWindow({
        project_layers: () => kept,
        set_files_layer: ({ paths, layer }) => (kept = marked(kept, paths, layer)),
        mark_layers_again: () => null,
      });
      const rendered = renderPopover({ tab: "layers", knowledge: knowledge(), ...overrides });
      const panel = within(rendered.dialog).getByRole("tabpanel", { name: "Слои" });
      const list = await within(panel).findByRole("list", { name: "Слои по папкам" });
      return { ...rendered, calls, panel, list };
    }
    const folders = (list: HTMLElement) => within(list).queryAllByRole("button").map((button) => button.textContent);
    const folder = (list: HTMLElement, name: string) =>
      within(list)
        .getAllByRole("button")
        .find((button) => button.textContent!.startsWith(`${name} `))!;
    const filesOf = (list: HTMLElement, name: string) =>
      within(within(folder(list, name).closest("li")!).getByRole("list"))
        .getAllByRole("listitem")
        .map((row) => row.querySelector("span")!.textContent);
    const layerOf = (within_: HTMLElement, name: string) => within(within_).getByRole("combobox", { name: `Слой ${name}` });

    const SHOP: FileMark[] = [
      { path: "README.md", layer: "docs", by: "claude_code" },
      { path: "docs/adr/0001.md", layer: "docs", by: "claude_code" },
      { path: "docs/client/brief.md", layer: "client", by: "claude_code" },
      { path: "docs/client/meetings/kickoff.md", layer: "client", by: "claude_code" },
      { path: "docs/plan.md", layer: "docs", by: "claude_code" },
      { path: "src/main.rs", layer: "code", by: "claude_code" },
      { path: "src/notes.md", layer: "client", by: "person" },
      { path: "src/shop.rs", layer: "code", by: "claude_code" },
    ];

    it("folds the files into the fewest folders that tell the layers, the files of the root last", async () => {
      const { list } = await openLayers({}, SHOP);

      expect(folders(list)).toEqual([
        "docs — сами файлы 1 файл",
        "docs/adr 1 файл",
        "docs/client 2 файла",
        "src 3 файла · 1 в другом слое",
        "Файлы в корне проекта 1 файл",
      ]);
      expect(layerOf(list, "папки docs/client")).toHaveDisplayValue("Заказчик");
      expect(layerOf(list, "папки src")).toHaveDisplayValue("Код");
      expect(layerOf(list, "файлов в папке docs")).toHaveDisplayValue("Техдок");
      expect(layerOf(list, "файлов в корне проекта")).toHaveDisplayValue("Техдок");
    });

    it("unfolds a folder to its files with who set each layer, those of another layer first", async () => {
      const { user, list } = await openLayers({}, SHOP);
      expect(within(list).queryByRole("combobox", { name: "Слой src/main.rs" })).not.toBeInTheDocument();

      await user.click(folder(list, "src"));

      expect(folder(list, "src")).toHaveAttribute("aria-expanded", "true");
      expect(filesOf(list, "src")).toEqual(["notes.md", "main.rs", "shop.rs"]);
      const row = (path: string) => layerOf(list, path).closest("li")!;
      expect(layerOf(list, "src/notes.md")).toHaveDisplayValue("Заказчик");
      expect(within(row("src/notes.md")).getByText("вручную")).toBeInTheDocument();
      expect(within(row("src/main.rs")).getByText("Claude Code")).toBeInTheDocument();

      await user.click(folder(list, "src"));
      expect(within(list).queryByRole("combobox", { name: "Слой src/main.rs" })).not.toBeInTheDocument();
    });

    it("sets the layer of a whole folder in one change", async () => {
      const { user, calls, list } = await openLayers({}, SHOP);

      await user.selectOptions(layerOf(list, "папки docs/client"), "Техдок");

      expect(callsOf(calls, "set_files_layer")).toEqual([
        { root: "D:\\LivingDocs", paths: ["docs/client/brief.md", "docs/client/meetings/kickoff.md"], layer: "docs" },
      ]);
      await waitFor(() => expect(layerOf(list, "папки docs/client")).toHaveDisplayValue("Техдок"));
    });

    it("brings the files of another layer and those without one to the layer the folder already shows", async () => {
      const files: FileMark[] = [...SHOP, { path: "src/new.rs", layer: null, by: null }];
      const { user, calls, list } = await openLayers({}, files);
      expect(folder(list, "src")).toHaveTextContent("4 файла · 1 в другом слое · 1 без слоя");
      expect(layerOf(list, "папки src")).toHaveDisplayValue("Код");
      /* A browser tells of no change when the option chosen is the current one; user-event does, so it is checked here. */
      expect(layerOf(list, "папки src")).not.toHaveValue("code");

      await user.selectOptions(layerOf(list, "папки src"), "Код");

      expect(callsOf(calls, "set_files_layer")).toEqual([
        { root: "D:\\LivingDocs", paths: ["src/main.rs", "src/notes.md", "src/shop.rs", "src/new.rs"], layer: "code" },
      ]);
      await waitFor(() => expect(folder(list, "src").textContent).toBe("src 4 файла"));
      expect(layerOf(list, "папки src")).toHaveValue("code");
    });

    it("reads the layers again after a refusal, so a file gone from a folder does not hold the folder back", async () => {
      const { user, panel, list } = await openLayers({}, SHOP);
      const left = SHOP.filter(({ path }) => path !== "docs/client/brief.md");
      const calls = mockWindow({
        project_layers: () => left,
        set_files_layer: ({ paths, layer }) => {
          if ((paths as string[]).includes("docs/client/brief.md")) throw { kind: "internal", message: "«docs/client/brief.md» нет среди файлов" };
          return marked(left, paths, layer);
        },
      });

      await user.selectOptions(layerOf(list, "папки docs/client"), "Техдок");
      expect(await within(panel).findByRole("alert")).toHaveTextContent("«docs/client/brief.md» нет среди файлов");
      await waitFor(() => expect(folder(list, "docs/client")).toHaveTextContent("1 файл"));
      await user.selectOptions(layerOf(list, "папки docs/client"), "Техдок");

      await waitFor(() => expect(layerOf(list, "папки docs/client")).toHaveDisplayValue("Техдок"));
      expect(callsOf(calls, "set_files_layer")).toHaveLength(2);
      expect(within(panel).queryByRole("alert")).not.toBeInTheDocument();
    });

    it("keeps the folders where they are when a file in one gets another layer", async () => {
      const { user, calls, list } = await openLayers({}, SHOP);
      await user.click(folder(list, "docs/client"));

      await user.selectOptions(layerOf(list, "docs/client/meetings/kickoff.md"), "Вне слоёв");

      expect(callsOf(calls, "set_files_layer")).toEqual([
        { root: "D:\\LivingDocs", paths: ["docs/client/meetings/kickoff.md"], layer: "none" },
      ]);
      await waitFor(() => expect(layerOf(list, "docs/client/meetings/kickoff.md")).toHaveDisplayValue("Вне слоёв"));
      expect(within(layerOf(list, "docs/client/meetings/kickoff.md").closest("li")!).getByText("вручную")).toBeInTheDocument();
      expect(folders(list)).toHaveLength(5);
      expect(folder(list, "docs/client")).toHaveTextContent("2 файла · 1 в другом слое");
      expect(folder(list, "docs/client")).toHaveAttribute("aria-expanded", "true");
    });

    it("folds the files anew once Claude Code has marked them otherwise", async () => {
      const { list, rendered, props } = await openLayers({}, SHOP);
      mockWindow({ project_layers: () => SHOP.map((file): FileMark => ({ ...file, layer: "docs", by: "claude_code" })) });

      rendered.rerender(<SettingsPopover {...props} knowledge={{ ...knowledge(), finished_at: "2026-12-14T12:00:00+02:00" }} />);

      await waitFor(() => expect(folders(list)).toEqual(["docs 4 файла", "src 3 файла", "Файлы в корне проекта 1 файл"]));
    });

    it("tells how many files each layer holds, and a layer chosen leaves only its files", async () => {
      const { user, calls, panel, list } = await openLayers({}, SHOP);
      const share = (name: string) => within(panel).getByRole("button", { name });
      expect(share("Заказчик 3")).toHaveAttribute("aria-pressed", "false");
      expect(share("Техдок 3")).toBeInTheDocument();
      expect(share("Код 2")).toBeInTheDocument();
      expect(share("Вне слоёв 0")).toBeInTheDocument();

      await user.click(share("Заказчик 3"));

      expect(share("Заказчик 3")).toHaveAttribute("aria-pressed", "true");
      expect(folders(list)).toEqual(["docs/client 2 файла", "src 1 из 3"]);
      expect(layerOf(list, "папки src")).toHaveDisplayValue("Заказчик");
      await user.selectOptions(layerOf(list, "папки src"), "Код");
      expect(callsOf(calls, "set_files_layer")).toEqual([{ root: "D:\\LivingDocs", paths: ["src/notes.md"], layer: "code" }]);
      await waitFor(() => expect(folders(list)).toEqual(["docs/client 2 файла"]));

      await user.click(share("Заказчик 2"));
      expect(folders(list)).toHaveLength(5);
    });

    it("finds files by a part of the path, unfolded, and a folder's layer goes only to those found", async () => {
      const { user, calls, panel, list } = await openLayers({}, SHOP);
      const search = within(panel).getByRole("searchbox", { name: "Поиск по пути" });

      await user.type(search, "SRC/M");

      expect(folders(list)).toEqual(["src 1 из 3"]);
      expect(filesOf(list, "src")).toEqual(["main.rs"]);
      await user.selectOptions(layerOf(list, "папки src"), "Техдок");
      expect(callsOf(calls, "set_files_layer")).toEqual([{ root: "D:\\LivingDocs", paths: ["src/main.rs"], layer: "docs" }]);
      await user.type(search, "nothing");
      expect(within(panel).getByText("Ничего не найдено")).toBeInTheDocument();
    });

    it("lists the files that wait for a layer where it tells why, and takes a layer for each", async () => {
      const { user, calls, panel } = await openLayers();
      const waiting = within(panel).getByRole("list", { name: "Ждут слоя" });
      expect(within(waiting).getAllByRole("listitem")).toHaveLength(1);
      expect(layerOf(waiting, "notes/new.md")).toHaveDisplayValue("Не размечен");

      await user.selectOptions(layerOf(waiting, "notes/new.md"), "Заказчик");

      expect(callsOf(calls, "set_files_layer")).toEqual([{ root: "D:\\LivingDocs", paths: ["notes/new.md"], layer: "client" }]);
      await waitFor(() => expect(within(panel).queryByRole("list", { name: "Ждут слоя" })).not.toBeInTheDocument());
    });

    it("takes a layer for a folder whose files wait for one", async () => {
      const files: FileMark[] = [
        { path: "notes/a.md", layer: null, by: null },
        { path: "notes/b.md", layer: null, by: null },
        { path: "src/main.rs", layer: "code", by: "claude_code" },
      ];
      const { user, calls, list } = await openLayers({}, files);
      expect(folders(list)).toEqual(["notes 2 файла · 2 без слоя", "src 1 файл"]);
      expect(layerOf(list, "папки notes")).toHaveDisplayValue("Не размечен");

      await user.selectOptions(layerOf(list, "папки notes"), "Заказчик");

      expect(callsOf(calls, "set_files_layer")).toEqual([{ root: "D:\\LivingDocs", paths: ["notes/a.md", "notes/b.md"], layer: "client" }]);
    });

    it("offers no code layer for a PDF nor for a folder of PDFs", async () => {
      const { user, list } = await openLayers({}, [
        { path: "letters/brief.pdf", layer: "client", by: "claude_code" },
        { path: "src/chip.pdf", layer: "docs", by: "claude_code" },
        { path: "src/main.rs", layer: "code", by: "claude_code" },
      ]);
      await user.click(folder(list, "src"));

      const offered = (name: string) =>
        within(layerOf(list, name))
          .getAllByRole("option")
          .map((option) => option.textContent);
      expect(offered("папки letters")).toEqual(["Заказчик", "Техдок", "Вне слоёв"]);
      expect(offered("src/chip.pdf")).toEqual(["Заказчик", "Техдок", "Вне слоёв"]);
      expect(offered("папки src")).toEqual(["Заказчик", "Техдок", "Код", "Вне слоёв"]);
    });

    it("tells why a layer was not kept and shows the one it has", async () => {
      const { user, panel, list } = await openLayers();
      await user.click(folder(list, "docs"));
      mockWindow({
        project_layers: () => FILES,
        set_files_layer: () => {
          throw { kind: "internal", message: ".livingdocs.json не записан: занят" };
        },
      });

      await user.selectOptions(within(list).getByRole("combobox", { name: "Слой docs/plan.md" }), "Код");

      expect(await within(panel).findByRole("alert")).toHaveTextContent(".livingdocs.json не записан: занят");
      expect(within(list).getByRole("combobox", { name: "Слой docs/plan.md" })).toHaveDisplayValue("Техдок");
    });

    it("changes layers one after another, so an answer never undoes a later change", async () => {
      const { user, list } = await openLayers();
      await user.click(folder(list, "docs"));
      let kept = FILES;
      const done: (() => void)[] = [];
      const calls = mockWindow({
        project_layers: () => kept,
        set_files_layer: ({ paths, layer }) =>
          new Promise((resolve) =>
            done.push(() => {
              kept = marked(kept, paths, layer);
              resolve(kept);
            }),
          ),
      });

      await user.selectOptions(within(list).getByRole("combobox", { name: "Слой docs/plan.md" }), "Код");
      await user.selectOptions(within(list).getByRole("combobox", { name: "Слой docs/tz.md" }), "Техдок");
      expect(callsOf(calls, "set_files_layer")).toHaveLength(1);
      done[0]();
      await waitFor(() => expect(callsOf(calls, "set_files_layer")).toHaveLength(2));
      done[1]();

      await waitFor(() =>
        expect(within(list).getByRole("combobox", { name: "Слой docs/tz.md" })).toHaveDisplayValue("Техдок"),
      );
      expect(within(list).getByRole("combobox", { name: "Слой docs/plan.md" })).toHaveDisplayValue("Код");
    });

    it("keeps telling that a layer was not kept when the layers are read again", async () => {
      const { user, panel, list, rendered, props } = await openLayers();
      await user.click(folder(list, "docs"));
      let fail: (reason: unknown) => void = () => {};
      const calls = mockWindow({
        project_layers: () => FILES,
        set_files_layer: () => new Promise((_, reject) => (fail = reject)),
      });

      await user.selectOptions(within(list).getByRole("combobox", { name: "Слой docs/plan.md" }), "Код");
      rendered.rerender(
        <SettingsPopover {...props} knowledge={{ ...knowledge(), finished_at: "2026-12-14T12:00:00+02:00" }} />,
      );
      fail({ kind: "internal", message: ".livingdocs.json не записан: занят" });

      await waitFor(() => expect(callsOf(calls, "project_layers")).toHaveLength(2));
      expect(await within(panel).findByRole("alert")).toHaveTextContent(".livingdocs.json не записан: занят");
    });

    it("tells why new files are not marked and tries again on «Повторить»", async () => {
      const { user, calls, panel } = await openLayers({
        knowledge: knowledge({ state: "not_marked", reason: "Claude Code не ответил вовремя" }),
      });

      expect(within(panel).getByText(/Claude Code не ответил вовремя/)).toHaveTextContent(/новые файлы ждут/i);
      await user.click(within(panel).getByRole("button", { name: "Повторить" }));

      expect(callsOf(calls, "mark_layers_again")).toEqual([{ root: "D:\\LivingDocs" }]);
      expect(within(panel).getByRole("button", { name: "Повторить" })).toBeDisabled();
    });

    it("offers no «Повторить» without the notebook and tells the marking waits for the sign-in", async () => {
      const { calls, panel } = await openLayers({ knowledge: null, withoutNotebook: true });

      expect(within(panel).getByText(/новые файлы ждут/i)).toHaveTextContent(/войдите в Gemini Notebook/);
      expect(within(panel).queryByRole("button", { name: "Повторить" })).not.toBeInTheDocument();
      expect(callsOf(calls, "mark_layers_again")).toEqual([]);
    });

    it("still offers «Повторить» without the notebook's knowledge once the window is signed in", async () => {
      const { panel } = await openLayers({ knowledge: null, withoutNotebook: false });

      expect(within(panel).getByRole("button", { name: "Повторить" })).toBeEnabled();
    });

    it("says the layers follow the folders when the project was never marked", async () => {
      const { panel } = await openLayers(
        { knowledge: knowledge({ state: "not_marked", reason: "Нужен Claude Code" }) },
        FILES.slice(1),
      );

      expect(within(panel).getByText(/Нужен Claude Code/)).toHaveTextContent(/слои следуют из папок/i);
    });

    it.each([
      ["never asked for", knowledge({ state: "needs_consent" }), consent({ consent: { allowed: false, answered: false, problem: null } })],
      [
        "refused",
        knowledge({ state: "not_marked", reason: "Отправка в Claude Code не разрешена" }),
        consent({ consent: { allowed: false, answered: true, problem: null } }),
      ],
    ])("leads to the consents when the consent was %s", async (_, status, editModelConsent) => {
      const { user, props, panel } = await openLayers({ knowledge: status, editModelConsent });

      expect(within(panel).queryByRole("button", { name: "Повторить" })).not.toBeInTheDocument();
      await user.click(within(panel).getByRole("button", { name: "Открыть разрешения" }));

      expect(props.onTab).toHaveBeenCalledWith("consents");
    });

    it("says the layers are being marked and offers no second run", async () => {
      const { panel } = await openLayers({ knowledge: knowledge(undefined, "marking") });

      expect(within(panel).getByRole("status")).toHaveTextContent("Claude Code размечает слои…");
      expect(within(panel).queryByRole("button", { name: "Повторить" })).not.toBeInTheDocument();
    });

    it("reads the layers again once a sync has finished", async () => {
      const { calls, rendered, props } = await openLayers();
      expect(callsOf(calls, "project_layers")).toHaveLength(1);

      rendered.rerender(
        <SettingsPopover {...props} knowledge={{ ...knowledge(), finished_at: "2026-12-14T12:00:00+02:00" }} />,
      );

      await waitFor(() => expect(callsOf(calls, "project_layers")).toHaveLength(2));
    });

    it("shows the first files of a large folder and asks to narrow the search", async () => {
      const many = Array.from({ length: 250 }, (_, n): FileMark => ({ path: `src/${n}.ts`, layer: "code", by: "claude_code" }));
      const { user, list } = await openLayers({}, many);
      expect(folders(list)).toEqual(["src 250 файлов"]);

      await user.click(folder(list, "src"));

      expect(filesOf(list, "src")).toHaveLength(200);
      expect(within(list).getByText("Ещё 50 — уточните поиск")).toBeInTheDocument();
    });

    it("shows no more files for a search that finds many in several folders, yet each folder opened by hand in full", async () => {
      const many = (folder: string, layer: FileLayer) =>
        Array.from({ length: 150 }, (_, n): FileMark => ({ path: `${folder}/${n}.md`, layer, by: "claude_code" }));
      const { user, panel, list } = await openLayers({}, [...many("a", "docs"), ...many("b", "client")]);
      await user.click(folder(list, "a"));
      await user.click(folder(list, "b"));
      expect([filesOf(list, "a").length, filesOf(list, "b").length]).toEqual([150, 150]);

      await user.type(within(panel).getByRole("searchbox", { name: "Поиск по пути" }), "md");

      expect([filesOf(list, "a").length, filesOf(list, "b").length]).toEqual([150, 50]);
      expect(within(list).getByText("Ещё 100 — уточните поиск")).toBeInTheDocument();
    });

    it("tells why the layers cannot be read", async () => {
      mockWindow({
        project_layers: () => {
          throw { kind: "internal", message: "Разметка слоёв в .livingdocs.json не читается" };
        },
      });
      const { dialog } = renderPopover({ tab: "layers", knowledge: knowledge() });

      expect(await within(dialog).findByRole("alert")).toHaveTextContent("Разметка слоёв в .livingdocs.json не читается");
    });
  });
});
