import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";

import type { Discussion, KnowledgeStatus, Settings } from "./api";
import { Shell } from "./Shell";
import {
  FAKE_SETTINGS,
  FRESH,
  GIVEN,
  PROJECT,
  REAL_SETTINGS,
  REFUSED,
  UNASKED,
  callsOf,
  mockWindow,
} from "./test-backend";

const KEPT: Discussion = {
  remarks: [
    { kind: "question", text: "Почему ядро на Rust?", citations: [], at: "2026-12-09T10:00:00+02:00" },
    { kind: "answer", text: "Так решил автор.", citations: [], at: "2026-12-09T10:00:05+02:00" },
  ],
};

async function renderShell() {
  const user = userEvent.setup();
  const view = render(<Shell />);
  await screen.findByRole("button", { name: "Знания актуальны" });
  return { user, ...view };
}

const leftPane = () => screen.getByRole("complementary", { name: "Чаты и файлы" });
const rightPane = () => screen.getByRole("complementary", { name: "Создать" });

async function openSettings(user: ReturnType<typeof userEvent.setup>) {
  await user.click(screen.getByRole("button", { name: "Профиль и настройки" }));
  return screen.getByRole("dialog", { name: "Профиль и настройки" });
}

afterEach(() => {
  localStorage.clear();
});

describe("Shell", () => {
  describe("window", () => {
    it("puts chats and files on the left, the chat in the middle and «Создать» on the right", async () => {
      mockWindow();
      await renderShell();

      expect(within(leftPane()).getByText((_, element) => element?.classList.contains("wordmark") === true)).toHaveTextContent(
        /^LivingDocs$/,
      );
      expect(within(screen.getByRole("main")).getByRole("region", { name: "Чат с блокнотом" })).toBeInTheDocument();
      expect(within(rightPane()).getByRole("heading", { name: "Создать" })).toBeInTheDocument();
      expect(await within(rightPane()).findByRole("region", { name: "Медиа" })).toBeInTheDocument();
    });

    it("has neither a sync button nor a folder field nor consent boxes", async () => {
      mockWindow();
      await renderShell();

      expect(screen.queryByRole("button", { name: /Синхронизировать/ })).not.toBeInTheDocument();
      expect(screen.queryByRole("textbox", { name: "Папка проекта" })).not.toBeInTheDocument();
      expect(screen.queryByRole("checkbox")).not.toBeInTheDocument();
    });

    it("shows the current discussion under «Чаты» and the project's files under «Файлы»", async () => {
      mockWindow();
      const { user } = await renderShell();

      expect(within(leftPane()).getByRole("tab", { name: "Чаты" })).toHaveAttribute("aria-selected", "true");
      expect(within(leftPane()).getByRole("button", { name: "Текущее обсуждение" })).toBeInTheDocument();
      expect(within(leftPane()).queryByRole("region", { name: "Файлы проекта" })).not.toBeInTheDocument();

      await user.click(within(leftPane()).getByRole("tab", { name: "Файлы" }));

      expect(within(leftPane()).getByRole("region", { name: "Файлы проекта" })).toBeInTheDocument();
      expect(within(leftPane()).queryByRole("button", { name: "Текущее обсуждение" })).not.toBeInTheDocument();
    });

    it("collapses either side into a rail and remembers it after the window reopens", async () => {
      mockWindow();
      const { user, unmount } = await renderShell();

      await user.click(screen.getByRole("button", { name: "Свернуть левую панель" }));
      await user.click(screen.getByRole("button", { name: "Свернуть правую панель" }));

      expect(within(leftPane()).queryByRole("tablist")).not.toBeInTheDocument();
      expect(within(rightPane()).queryByRole("region", { name: "Медиа" })).not.toBeInTheDocument();
      unmount();
      await renderShell();
      expect(screen.getByRole("button", { name: "Развернуть левую панель" })).toBeInTheDocument();
      expect(screen.getByRole("button", { name: "Развернуть панель создания" })).toBeInTheDocument();

      await user.click(screen.getByRole("button", { name: "Развернуть левую панель" }));
      await user.click(screen.getByRole("button", { name: "Развернуть панель создания" }));

      expect(within(leftPane()).getByRole("tablist")).toBeInTheDocument();
      expect(within(rightPane()).getByRole("region", { name: "Медиа" })).toBeInTheDocument();
    });

    it("opens the files from the collapsed rail", async () => {
      mockWindow();
      const { user } = await renderShell();
      await user.click(screen.getByRole("button", { name: "Свернуть левую панель" }));

      await user.click(within(leftPane()).getByRole("button", { name: "Файлы проекта" }));

      expect(within(leftPane()).getByRole("region", { name: "Файлы проекта" })).toBeInTheDocument();
    });
  });

  describe("knowledge", () => {
    it("opens the default project once settings are known and polls its knowledge, never syncing itself", async () => {
      const calls = mockWindow();
      await renderShell();

      expect(callsOf(calls, "open_project")).toEqual([{ root: PROJECT }]);
      await waitFor(() => expect(callsOf(calls, "knowledge_status")).toContainEqual({ root: PROJECT }), { timeout: 2500 });
      const cmds = calls.map((call) => call.cmd);
      expect(cmds).not.toContain("sync");
      expect(cmds).not.toContain("notebook_freshness");
      expect(cmds).not.toContain("last_background_sync");
    });

    it("lets a question go while knowledge is being updated, but holds the analysis", async () => {
      const syncing: KnowledgeStatus = { state: "syncing", summary: null, error: null, finished_at: null };
      mockWindow({ open_project: () => syncing, knowledge_status: () => syncing });
      const user = userEvent.setup();
      render(<Shell />);

      expect(await screen.findByRole("button", { name: "Обновляю знания…" })).toBeInTheDocument();
      await user.type(screen.getByLabelText("Вопрос"), "Что такое пакет?");
      expect(screen.getByRole("button", { name: "Спросить" })).toBeEnabled();
      expect(screen.getByRole("button", { name: "Найти несоответствия" })).toBeDisabled();
    });

    it("asks for the project's files again once a sync finishes", async () => {
      let finished = FRESH.finished_at;
      const calls = mockWindow({ knowledge_status: () => ({ ...FRESH, finished_at: finished }) });
      const { user } = await renderShell();
      await user.click(within(leftPane()).getByRole("tab", { name: "Файлы" }));
      await waitFor(() => expect(callsOf(calls, "project_files").length).toBeGreaterThan(0));
      const before = callsOf(calls, "project_files").length;

      finished = "2026-12-09T10:45:00+02:00";

      await waitFor(() => expect(callsOf(calls, "project_files").length).toBeGreaterThan(before), { timeout: 3000 });
    });

    it("captions chat questions with the project folder and the provider in use", async () => {
      mockWindow();
      const { user } = await renderShell();

      await user.type(screen.getByLabelText("Вопрос"), "Что такое пакет?");
      await user.click(screen.getByRole("button", { name: "Спросить" }));

      expect(await screen.findByText("LivingDocs · Фейковый")).toBeInTheDocument();
    });
  });

  describe("notebook consent", () => {
    it("neither asks nor reads it with the fake provider", async () => {
      const calls = mockWindow({ get_consent: () => UNASKED });
      await renderShell();

      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
      expect(callsOf(calls, "get_consent")).toEqual([]);
    });

    it("asks a project never asked before on opening it, and saves the yes", async () => {
      let consent = UNASKED;
      const calls = mockWindow({
        get_settings: () => REAL_SETTINGS,
        get_consent: () => consent,
        set_consent: ({ allowed }) => (consent = { allowed: allowed as boolean, answered: true, problem: null }),
      });
      const user = userEvent.setup();
      render(<Shell />);

      const prompt = await screen.findByRole("dialog", { name: "Разрешить отправлять проект в Gemini Notebook?" });
      await user.click(within(prompt).getByRole("button", { name: "Разрешить" }));

      await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
      expect(callsOf(calls, "set_consent")).toEqual([{ root: PROJECT, allowed: true }]);
      expect(screen.getByRole("region", { name: "Чат с блокнотом" }).closest("[inert]")).toBeNull();
    });

    it("does not ask a project that already has the answer", async () => {
      const calls = mockWindow({ get_settings: () => REAL_SETTINGS, get_consent: () => GIVEN });
      await renderShell();

      expect(callsOf(calls, "get_consent")).toContainEqual({ root: PROJECT });
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    });

    it("keeps a refusal, dims the chat, files and feed, and leads from the header to the project settings", async () => {
      let consent = UNASKED;
      const calls = mockWindow({
        get_settings: () => REAL_SETTINGS,
        get_consent: () => consent,
        set_consent: ({ allowed }) => (consent = { allowed: allowed as boolean, answered: true, problem: null }),
        open_project: () => ({ state: "not_sent", summary: null, error: null, finished_at: null }),
        knowledge_status: () => ({ state: "not_sent", summary: null, error: null, finished_at: null }),
      });
      const user = userEvent.setup();
      render(<Shell />);

      await user.click(await screen.findByRole("button", { name: "Не разрешать" }));

      const allow = await screen.findByRole("button", { name: "Знания не отправляются — разрешить" });
      expect(callsOf(calls, "set_consent")).toEqual([{ root: PROJECT, allowed: false }]);
      expect(screen.getByRole("region", { name: "Чат с блокнотом" }).closest("[inert]")).not.toBeNull();
      expect(rightPane().querySelector("[inert]")).not.toBeNull();
      expect(leftPane().querySelector("[inert]")).not.toBeNull();

      await user.click(allow);

      const settings = screen.getByRole("dialog", { name: "Профиль и настройки" });
      expect(within(settings).getByRole("tab", { name: "Проект" })).toHaveAttribute("aria-selected", "true");
      expect(within(settings).getByRole("switch", { name: /Gemini Notebook/ })).not.toBeChecked();
    });

    it("says nothing is sent while the project refused even before the backend says so", async () => {
      mockWindow({ get_settings: () => REAL_SETTINGS, get_consent: () => REFUSED });
      render(<Shell />);

      expect(await screen.findByRole("button", { name: "Знания не отправляются — разрешить" })).toBeInTheDocument();
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    });

    it("turns the refusal into consent from the settings and opens the project again", async () => {
      const calls = mockWindow({ get_settings: () => REAL_SETTINGS, get_consent: () => REFUSED });
      const user = userEvent.setup();
      render(<Shell />);
      await user.click(await screen.findByRole("button", { name: "Знания не отправляются — разрешить" }));

      await user.click(screen.getByRole("switch", { name: /Gemini Notebook/ }));

      await waitFor(() => expect(callsOf(calls, "set_consent")).toEqual([{ root: PROJECT, allowed: true }]));
      await waitFor(() => expect(callsOf(calls, "open_project").length).toBeGreaterThan(1));
      expect(screen.getByRole("region", { name: "Чат с блокнотом" }).closest("[inert]")).toBeNull();
    });
  });

  describe("Claude Code consent", () => {
    const editsButton = () => screen.getByRole("button", { name: "Внести договорённости в проект" });

    function mockUnasked() {
      let consent = UNASKED;
      return mockWindow({
        get_settings: () => REAL_SETTINGS,
        discussion: () => KEPT,
        get_edit_model_consent: () => consent,
        set_edit_model_consent: ({ allowed }) => (consent = { allowed: allowed as boolean, answered: true, problem: null }),
        propose_edits: () => ({ edits: [], file_hashes: {}, warnings: [] }),
      });
    }

    it("asks on the first «Внести договорённости в проект» and runs the edit model once allowed", async () => {
      const calls = mockUnasked();
      const { user } = await renderShell();
      await screen.findByText("Почему ядро на Rust?");

      await user.click(editsButton());
      const card = screen.getByRole("dialog", { name: "Разрешить Claude Code читать проект?" });
      expect(callsOf(calls, "propose_edits")).toEqual([]);
      await user.click(within(card).getByRole("button", { name: "Разрешить и продолжить" }));

      await waitFor(() => expect(callsOf(calls, "propose_edits")).toEqual([{ root: PROJECT }]));
      expect(callsOf(calls, "set_edit_model_consent")).toEqual([{ root: PROJECT, allowed: true }]);
    });

    it("keeps «Не сейчас» as a refusal and does not ask again", async () => {
      const calls = mockUnasked();
      const { user } = await renderShell();
      await screen.findByText("Почему ядро на Rust?");

      await user.click(editsButton());
      await user.click(screen.getByRole("button", { name: "Не сейчас" }));

      await waitFor(() => expect(editsButton()).toBeDisabled());
      expect(editsButton()).toHaveAccessibleDescription(/запрещена в настройках проекта/);
      expect(callsOf(calls, "set_edit_model_consent")).toEqual([{ root: PROJECT, allowed: false }]);
      expect(callsOf(calls, "propose_edits")).toEqual([]);
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    });
  });

  describe("settings", () => {
    it("shows the accounts in the profile and opens the app settings from it", async () => {
      mockWindow();
      const { user } = await renderShell();

      expect(within(leftPane()).getByText("аккаунты подключены")).toBeInTheDocument();
      const settings = await openSettings(user);

      expect(within(settings).getByRole("tab", { name: "Приложение" })).toHaveAttribute("aria-selected", "true");
      expect(within(settings).getByText("me@example.com")).toBeInTheDocument();
    });

    it("says in the profile when an account needs a login", async () => {
      mockWindow({ accounts: () => ({ notebook: { state: "unknown" }, claude_code: { state: "found", version: "2.1.3" } }) });
      await renderShell();

      expect(await within(leftPane()).findByText("нужен вход")).toBeInTheDocument();
    });

    it("switches to the real provider, saving the whole settings, and asks about consent then", async () => {
      const calls = mockWindow();
      const { user } = await renderShell();
      const settings = await openSettings(user);

      await user.selectOptions(within(settings).getByRole("combobox", { name: "Провайдер" }), "notebooklm");

      await waitFor(() =>
        expect(callsOf(calls, "save_settings")).toEqual([{ settings: { ...FAKE_SETTINGS, provider: "notebooklm" } }]),
      );
      await waitFor(() => expect(callsOf(calls, "get_consent")).toContainEqual({ root: PROJECT }));
    });

    it("holds notebook actions until a provider switch is saved", async () => {
      let finishSaving: (value: null) => void = () => {};
      const calls = mockWindow({ save_settings: () => new Promise<null>((resolve) => (finishSaving = resolve)) });
      const { user } = await renderShell();
      await user.type(screen.getByLabelText("Вопрос"), "Что такое пакет?");
      const infographic = await screen.findByRole("button", { name: "Инфографика" });
      const settings = await openSettings(user);

      await user.selectOptions(within(settings).getByRole("combobox", { name: "Провайдер" }), "notebooklm");

      await waitFor(() => expect(callsOf(calls, "save_settings")).toHaveLength(1));
      expect(screen.getByRole("button", { name: "Спросить" })).toBeDisabled();
      expect(infographic).toBeDisabled();
      expect(within(settings).getByRole("combobox", { name: "Провайдер" })).toBeDisabled();

      await act(async () => finishSaving(null));

      await waitFor(() => expect(screen.getByRole("button", { name: "Спросить" })).toBeEnabled());
    });

    it("keeps showing the provider in use when saving the choice fails", async () => {
      mockWindow({
        save_settings: () => {
          throw { kind: "internal", message: "Внутренняя ошибка: настройки не сохранены" };
        },
      });
      const { user } = await renderShell();
      const settings = await openSettings(user);

      await user.selectOptions(within(settings).getByRole("combobox", { name: "Провайдер" }), "notebooklm");

      expect(await within(settings).findByText("Внутренняя ошибка: настройки не сохранены")).toBeInTheDocument();
      expect(within(settings).getByRole("combobox", { name: "Провайдер" })).toHaveValue("fake");
      expect(within(settings).getByRole("combobox", { name: "Провайдер" })).toBeEnabled();
    });

    it("saves the CLI path once the field loses focus", async () => {
      const calls = mockWindow({ get_settings: (): Settings => REAL_SETTINGS });
      const { user } = await renderShell();
      const settings = await openSettings(user);

      await user.type(within(settings).getByLabelText("Путь к notebooklm"), "C:\\venv\\notebooklm.exe");
      expect(callsOf(calls, "save_settings")).toEqual([]);
      await user.tab();

      await waitFor(() =>
        expect(callsOf(calls, "save_settings")).toEqual([
          { settings: { ...REAL_SETTINGS, notebooklm_path: "C:\\venv\\notebooklm.exe" } },
        ]),
      );
    });

    it("opens another folder through the system picker", async () => {
      const calls = mockWindow({ "plugin:dialog|open": () => "D:\\Other" });
      const { user } = await renderShell();
      const settings = await openSettings(user);
      await user.click(within(settings).getByRole("tab", { name: "Проект" }));

      await user.click(within(settings).getByRole("button", { name: "Открыть другую папку…" }));

      await waitFor(() => expect(callsOf(calls, "open_project")).toContainEqual({ root: "D:\\Other" }));
      expect(within(settings).getByText("D:\\Other")).toBeInTheDocument();
    });

    it("keeps the folder when the picker is closed without choosing", async () => {
      const calls = mockWindow({ "plugin:dialog|open": () => null });
      const { user } = await renderShell();
      const settings = await openSettings(user);
      await user.click(within(settings).getByRole("tab", { name: "Проект" }));

      await user.click(within(settings).getByRole("button", { name: "Открыть другую папку…" }));

      await waitFor(() => expect(callsOf(calls, "plugin:dialog|open")).toHaveLength(1));
      expect(within(settings).getByText(PROJECT)).toBeInTheDocument();
      expect(callsOf(calls, "open_project")).toEqual([{ root: PROJECT }]);
    });

    it("shows why a consent file could not be read", async () => {
      const problem = "Файл .livingdocs.json не читается: expected value at line 1 — отправка не разрешена";
      mockWindow({
        get_settings: () => REAL_SETTINGS,
        get_consent: () => GIVEN,
        get_edit_model_consent: () => ({ allowed: false, answered: true, problem }),
      });
      const { user } = await renderShell();
      const settings = await openSettings(user);
      await user.click(within(settings).getByRole("tab", { name: "Проект" }));

      expect(within(settings).getByText(problem)).toBeInTheDocument();
    });
  });
});
