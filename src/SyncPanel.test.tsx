import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { mockIPC } from "@tauri-apps/api/mocks";
import { afterEach, describe, expect, it, vi } from "vitest";

import type { BackgroundSync, CommandError, ConsentState, Freshness, Settings, SyncSummary } from "./api";
import { SyncPanel } from "./SyncPanel";

type SyncHandler = (root: string) => SyncSummary | Promise<SyncSummary>;
type FreshnessHandler = (root: string) => Freshness;
type BackgroundHandler = (root: string) => BackgroundSync | null;

const upToDate: FreshnessHandler = () => ({ state: "up_to_date" });

const fakeSettings: Settings = { provider: "fake", notebooklm_path: null };

function mockBackend(
  onSync: SyncHandler,
  defaultRoot: string | null = "D:\\LivingDocs",
  onFreshness: FreshnessHandler = upToDate,
  settings: Settings | Promise<Settings> = fakeSettings,
  onSaveSettings: () => null | Promise<null> = () => null,
  onBackground: BackgroundHandler = () => null,
  consent: ConsentState | Promise<ConsentState> = { allowed: false, problem: null },
  editModelConsent: ConsentState | Promise<ConsentState> = { allowed: false, problem: null },
) {
  const calls: Array<{ cmd: string; args: unknown }> = [];
  mockIPC((cmd, args) => {
    calls.push({ cmd, args });
    if (cmd === "default_project_root") return defaultRoot;
    if (cmd === "get_settings") return settings;
    if (cmd === "save_settings") return onSaveSettings();
    if (cmd === "sync") return onSync((args as { root: string }).root);
    if (cmd === "notebook_freshness") return onFreshness((args as { root: string }).root);
    if (cmd === "last_background_sync") return onBackground((args as { root: string }).root);
    if (cmd === "get_consent") return consent;
    if (cmd === "set_consent") return { allowed: (args as { allowed: boolean }).allowed, problem: null };
    if (cmd === "get_edit_model_consent") return editModelConsent;
    if (cmd === "set_edit_model_consent") return { allowed: (args as { allowed: boolean }).allowed, problem: null };
    if (cmd === "ask_in_discussion") return { answer: "Ответ блокнота", citations: [] };
    if (cmd === "discussion") return { remarks: [] };
    if (cmd === "media_supported") return true;
    if (cmd === "media_state") return { infographic: null, podcast: null, video: null, generating: null };
    if (cmd === "project_files") return [];
    if (cmd === "latest_report") return null;
    if (cmd === "analysis_state") return { state: "idle" };
    throw new Error(`unexpected command ${cmd}`);
  });
  return calls;
}

const syncButton = () => screen.getByRole("button", { name: "Синхронизировать" });
const staleWarning = /Блокнот устарел/;

async function renderWithDefaultRoot() {
  const user = userEvent.setup();
  render(<SyncPanel />);
  await waitFor(() => expect(screen.getByLabelText("Папка проекта")).toHaveValue("D:\\LivingDocs"));
  return user;
}

async function syncWithDefaultRoot() {
  const user = await renderWithDefaultRoot();
  await user.click(syncButton());
  return user;
}

const summary = (packages: SyncSummary["packages"]): SyncSummary => ({ project: "LivingDocs", packages });

const freshnessChecks = (calls: Array<{ cmd: string }>) =>
  calls.filter((call) => call.cmd === "notebook_freshness").length;

describe("SyncPanel", () => {
  it("puts the project and its files on the left, the chat in the middle and the media on the right", async () => {
    mockBackend(() => summary([]));
    await renderWithDefaultRoot();

    const [project, studio] = screen.getAllByRole("complementary");
    expect(project).toHaveAccessibleName("Проект");
    expect(within(project).getByRole("region", { name: "Файлы проекта" })).toBeInTheDocument();
    expect(within(project).getByRole("button", { name: "Синхронизировать" })).toBeInTheDocument();
    expect(within(screen.getByRole("main")).getByRole("region", { name: "Чат с блокнотом" })).toBeInTheDocument();
    expect(studio).toHaveAccessibleName("Студия");
    expect(await within(studio).findByRole("region", { name: "Медиа" })).toBeInTheDocument();
  });

  it("asks for the project's files again once a sync finishes", async () => {
    const calls = mockBackend(() => summary([{ name: "Глоссарий домена", kind: "docs", status: "added", source_id: "s2" }]));
    await renderWithDefaultRoot();
    await waitFor(() => expect(calls.filter((call) => call.cmd === "project_files").length).toBeGreaterThan(0));
    const before = calls.filter((call) => call.cmd === "project_files").length;

    await userEvent.setup().click(syncButton());

    await screen.findByRole("region", { name: "Итог синхронизации" });
    await waitFor(() => expect(calls.filter((call) => call.cmd === "project_files").length).toBeGreaterThan(before));
  });

  it("syncs the default project root and counts the glossary as added", async () => {
    const calls = mockBackend(() =>
      summary([{ name: "Глоссарий домена", kind: "docs", status: "added", source_id: "fake-source-2" }]),
    );

    await syncWithDefaultRoot();

    const report = await screen.findByRole("region", { name: "Итог синхронизации" });
    expect(within(report).getByText("добавлено 1")).toBeInTheDocument();
    expect(within(report).queryByRole("listitem")).not.toBeInTheDocument();
    expect(calls).toContainEqual({ cmd: "sync", args: { root: "D:\\LivingDocs" } });
  });

  it("counts changed and unchanged packages", async () => {
    mockBackend(() =>
      summary([
        { name: "Обзор проекта", kind: "docs", status: "unchanged", source_id: "s1" },
        { name: "Глоссарий домена", kind: "docs", status: "unchanged", source_id: "s2" },
        { name: "Архитектурные решения", kind: "docs", status: "replaced", source_id: "s9" },
        { name: "История разработки 2026-11", kind: "docs", status: "unchanged", source_id: "s4" },
        { name: "Спеки и тикеты", kind: "docs", status: "unchanged", source_id: "s5" },
      ]),
    );

    await syncWithDefaultRoot();

    expect(await screen.findByText("изменено 1, без изменений 4")).toBeInTheDocument();
    const report = screen.getByRole("region", { name: "Итог синхронизации" });
    expect(within(report).queryByRole("listitem")).not.toBeInTheDocument();
  });

  it("shows a removed package with its reason", async () => {
    mockBackend(() =>
      summary([
        { name: "Глоссарий домена", kind: "docs", status: "unchanged", source_id: "s2" },
        { name: "Спеки и тикеты", kind: "docs", status: "removed", reason: "пакета больше нет" },
      ]),
    );

    await syncWithDefaultRoot();

    expect(await screen.findByText("без изменений 1, удалено 1")).toBeInTheDocument();
    expect(screen.getByText(/Спеки и тикеты/)).toHaveTextContent("Спеки и тикеты — удалён: пакета больше нет");
  });

  it("shows a skipped package with its reason", async () => {
    mockBackend(() => summary([{ name: "Глоссарий домена", kind: "docs", status: "skipped", reason: "нет CONTEXT.md" }]));

    await syncWithDefaultRoot();

    expect(await screen.findByRole("listitem")).toHaveTextContent("Глоссарий домена — пропущен: нет CONTEXT.md");
  });

  it("shows the kind of a package it reports", async () => {
    mockBackend(() =>
      summary([
        { name: "Документация заказчика", kind: "client", status: "skipped", reason: "нет docs/client" },
        { name: "Код: src", kind: "code", status: "failed", reason: "не удалось прочитать" },
      ]),
    );

    await syncWithDefaultRoot();

    const [client, code] = await screen.findAllByRole("listitem");
    expect(client).toHaveTextContent("Документация заказчика — пропущен: нет docs/client");
    expect(within(client).getByText("документация заказчика")).toHaveClass("kind-badge--client");
    expect(within(code).getByText("код")).toHaveClass("kind-badge--code");
  });

  it("warns of a file a synced package left out, naming it", async () => {
    mockBackend(() =>
      summary([
        {
          name: "Документация заказчика",
          kind: "client",
          status: "unchanged",
          source_id: "s-1",
          warnings: ["docs/client/originals/scan.pdf — нет текстового слоя, файл пропущен"],
        },
        { name: "Глоссарий домена", kind: "docs", status: "unchanged", source_id: "s-2" },
      ]),
    );

    await syncWithDefaultRoot();

    const [client] = await screen.findAllByRole("listitem");
    expect(client).toHaveTextContent(
      "Документация заказчика — предупреждение: docs/client/originals/scan.pdf — нет текстового слоя, файл пропущен",
    );
    expect(screen.getAllByRole("listitem")).toHaveLength(1);
  });

  it("shows a failed package with its reason", async () => {
    mockBackend(() =>
      summary([{ name: "Глоссарий домена", kind: "docs", status: "failed", reason: "CONTEXT.md не в кодировке UTF-8" }]),
    );

    await syncWithDefaultRoot();

    expect(await screen.findByRole("listitem")).toHaveTextContent(
      "Глоссарий домена — ошибка: CONTEXT.md не в кодировке UTF-8",
    );
  });

  it("shows a sync error message and keeps the button usable", async () => {
    mockBackend(() => {
      const error: CommandError = { kind: "root_not_found", message: "Папка проекта не найдена: D:\\LivingDocs" };
      throw error;
    });

    await syncWithDefaultRoot();

    expect(await screen.findByRole("alert")).toHaveTextContent("Папка проекта не найдена: D:\\LivingDocs");
    expect(syncButton()).toBeEnabled();
  });

  it("disables the button while a sync is running", async () => {
    let finish: (value: SyncSummary) => void = () => {};
    mockBackend(() => new Promise<SyncSummary>((resolve) => (finish = resolve)));

    await syncWithDefaultRoot();

    expect(screen.getByRole("button", { name: "Синхронизация…" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Найти несоответствия" })).toBeDisabled();
    finish(summary([]));
    await waitFor(() => expect(syncButton()).toBeEnabled());
  });

  it("syncs the folder typed by the user", async () => {
    const calls = mockBackend(() => summary([]), null);
    const user = userEvent.setup();
    render(<SyncPanel />);

    expect(syncButton()).toBeDisabled();
    await user.type(screen.getByLabelText("Папка проекта"), "D:\\Other");
    await user.click(syncButton());

    await waitFor(() => expect(calls).toContainEqual({ cmd: "sync", args: { root: "D:\\Other" } }));
  });

  it("warns on open when the repository has commits newer than the last sync", async () => {
    const calls = mockBackend(() => summary([]), "D:\\LivingDocs", () => ({ state: "stale" }));

    await renderWithDefaultRoot();

    expect(await screen.findByText(staleWarning)).toBeInTheDocument();
    expect(calls).toContainEqual({ cmd: "notebook_freshness", args: { root: "D:\\LivingDocs" } });
  });

  it("does not warn when the notebook is up to date", async () => {
    const calls = mockBackend(() => summary([]));

    await renderWithDefaultRoot();

    await waitFor(() => expect(freshnessChecks(calls)).toBe(1));
    expect(screen.queryByText(staleWarning)).not.toBeInTheDocument();
  });

  it("drops the warning once a sync brings the notebook up to date", async () => {
    let state: Freshness["state"] = "stale";
    mockBackend(
      () => {
        state = "up_to_date";
        return summary([]);
      },
      "D:\\LivingDocs",
      () => ({ state }),
    );

    const user = await renderWithDefaultRoot();
    expect(await screen.findByText(staleWarning)).toBeInTheDocument();
    await user.click(syncButton());

    await waitFor(() => expect(screen.queryByText(staleWarning)).not.toBeInTheDocument());
  });

  it("rechecks freshness when the window regains focus", async () => {
    let state: Freshness["state"] = "up_to_date";
    const calls = mockBackend(() => summary([]), "D:\\LivingDocs", () => ({ state }));

    await renderWithDefaultRoot();
    await waitFor(() => expect(freshnessChecks(calls)).toBe(1));
    state = "stale";
    fireEvent.focus(window);

    expect(await screen.findByText(staleWarning)).toBeInTheDocument();
  });

  it("shows a damaged manifest found by the freshness check until a check succeeds", async () => {
    const damaged: CommandError = {
      kind: "manifest",
      message: "Ошибка манифеста: манифест C:\\manifests\\ab.json повреждён: EOF while parsing",
    };
    let failure: CommandError | null = damaged;
    mockBackend(() => summary([]), "D:\\LivingDocs", () => {
      if (failure) throw failure;
      return { state: "up_to_date" };
    });

    await renderWithDefaultRoot();

    expect(await screen.findByRole("alert")).toHaveTextContent("манифест C:\\manifests\\ab.json повреждён");
    failure = null;
    fireEvent.focus(window);
    await waitFor(() => expect(screen.queryByRole("alert")).not.toBeInTheDocument());
  });

  it("drops the damaged manifest message once another folder is typed", async () => {
    const damaged: CommandError = { kind: "manifest", message: "Ошибка манифеста: манифест ab.json повреждён" };
    mockBackend(() => summary([]), "D:\\LivingDocs", () => {
      throw damaged;
    });
    const user = await renderWithDefaultRoot();
    expect(await screen.findByRole("alert")).toHaveTextContent("ab.json повреждён");

    await user.type(screen.getByLabelText("Папка проекта"), "-007");

    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("shows a damaged manifest once when the sync and the freshness check both hit it", async () => {
    const damaged: CommandError = { kind: "manifest", message: "Ошибка манифеста: манифест ab.json повреждён" };
    const calls = mockBackend(
      () => {
        throw damaged;
      },
      "D:\\LivingDocs",
      () => {
        throw damaged;
      },
    );
    const user = await renderWithDefaultRoot();
    await waitFor(() => expect(freshnessChecks(calls)).toBe(1));

    await user.click(syncButton());

    await waitFor(() => expect(freshnessChecks(calls)).toBe(2));
    await act(async () => {});
    expect(screen.getAllByRole("alert")).toHaveLength(1);
  });

  it("stays quiet when the freshness check cannot find the folder being typed", async () => {
    const missing: CommandError = { kind: "root_not_found", message: "Папка проекта не найдена: D:\\LivingDo" };
    const calls = mockBackend(() => summary([]), "D:\\LivingDocs", () => {
      throw missing;
    });

    await renderWithDefaultRoot();

    await waitFor(() => expect(freshnessChecks(calls)).toBe(1));
    await act(async () => {});
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("hides the summary while another folder is typed and shows it again for the synced one", async () => {
    mockBackend(() => summary([{ name: "Глоссарий домена", kind: "docs", status: "added", source_id: "fake-source-2" }]));
    const user = await syncWithDefaultRoot();
    const report = () => screen.queryByRole("region", { name: "Итог синхронизации" });
    await waitFor(() => expect(report()).toBeInTheDocument());

    await user.type(screen.getByLabelText("Папка проекта"), "-007");
    expect(report()).not.toBeInTheDocument();

    await user.type(screen.getByLabelText("Папка проекта"), "{Backspace>4/}");
    expect(report()).toBeInTheDocument();
  });

  describe("upload consent", () => {
    const realSettings: Settings = { provider: "notebooklm", notebooklm_path: null };
    const consentLabel = "Разрешаю отправлять этот проект в Gemini Notebook";
    const consentBox = () => screen.findByRole("checkbox", { name: consentLabel });
    const consentCalls = (calls: Array<{ cmd: string; args: unknown }>, cmd: string) =>
      calls.filter((call) => call.cmd === cmd).map((call) => call.args);

    function mockRealProvider(consent: ConsentState) {
      return mockBackend(() => summary([]), "D:\\LivingDocs", upToDate, realSettings, () => null, () => null, consent);
    }

    it("neither shows the box nor asks about consent with the fake provider", async () => {
      const calls = mockBackend(() => summary([]));
      await renderWithDefaultRoot();
      await screen.findByLabelText("Провайдер");

      expect(screen.queryByRole("checkbox", { name: consentLabel })).not.toBeInTheDocument();
      expect(syncButton()).toBeEnabled();
      expect(consentCalls(calls, "get_consent")).toEqual([]);
    });

    it("keeps the sync button off without consent and says why", async () => {
      const calls = mockRealProvider({ allowed: false, problem: null });
      await renderWithDefaultRoot();

      expect(await consentBox()).not.toBeChecked();
      expect(syncButton()).toBeDisabled();
      expect(syncButton()).toHaveAccessibleDescription(
        "Синхронизация недоступна: отправка в Gemini Notebook не разрешена для этого проекта.",
      );
      expect(consentCalls(calls, "get_consent")).toContainEqual({ root: "D:\\LivingDocs" });
    });

    it("keeps the analysis off without consent and frees it once consent is there", async () => {
      const analyze = () => screen.getByRole("button", { name: "Найти несоответствия" });
      mockRealProvider({ allowed: false, problem: null });
      const user = await renderWithDefaultRoot();

      await consentBox();
      expect(analyze()).toBeDisabled();

      await user.click(await consentBox());
      await waitFor(() => expect(analyze()).toBeEnabled());
    });

    it("lets the project sync once consent is there", async () => {
      mockRealProvider({ allowed: true, problem: null });
      await renderWithDefaultRoot();

      expect(await consentBox()).toBeChecked();
      await waitFor(() => expect(syncButton()).toBeEnabled());
      expect(syncButton()).not.toHaveAccessibleDescription();
    });

    it("saves the consent when the box is ticked and frees the sync button", async () => {
      const calls = mockRealProvider({ allowed: false, problem: null });
      const user = await renderWithDefaultRoot();

      await user.click(await consentBox());

      await waitFor(() => expect(syncButton()).toBeEnabled());
      expect(await consentBox()).toBeChecked();
      expect(consentCalls(calls, "set_consent")).toEqual([{ root: "D:\\LivingDocs", allowed: true }]);
    });

    it("saves a refusal when the box is cleared and turns the sync button off", async () => {
      const calls = mockRealProvider({ allowed: true, problem: null });
      const user = await renderWithDefaultRoot();
      await waitFor(async () => expect(await consentBox()).toBeChecked());

      await user.click(await consentBox());

      await waitFor(() => expect(syncButton()).toBeDisabled());
      expect(consentCalls(calls, "set_consent")).toEqual([{ root: "D:\\LivingDocs", allowed: false }]);
    });

    it("shows why a consent file could not be read", async () => {
      const problem = "Файл .livingdocs.json не читается: expected value at line 1 — отправка не разрешена";
      mockRealProvider({ allowed: false, problem });
      await renderWithDefaultRoot();

      expect(await screen.findByText(problem)).toBeInTheDocument();
      expect(await consentBox()).not.toBeChecked();
      expect(syncButton()).toBeDisabled();
    });
  });

  describe("edit model consent", () => {
    const realSettings: Settings = { provider: "notebooklm", notebooklm_path: null };
    const editModelLabel = "Разрешаю отправлять этот проект в Claude Code (Anthropic)";
    const editModelBox = () => screen.findByRole("checkbox", { name: editModelLabel });
    const callsOf = (calls: Array<{ cmd: string; args: unknown }>, cmd: string) =>
      calls.filter((call) => call.cmd === cmd).map((call) => call.args);
    const proposeButton = () => screen.getByRole("button", { name: "Предложить правки" });

    function mockRealProvider(editModelConsent: ConsentState | Promise<ConsentState>) {
      return mockBackend(
        () => summary([]),
        "D:\\LivingDocs",
        upToDate,
        realSettings,
        () => null,
        () => null,
        { allowed: true, problem: null },
        editModelConsent,
      );
    }

    it("neither shows the box nor asks about it with the fake provider", async () => {
      const calls = mockBackend(() => summary([]));
      await renderWithDefaultRoot();
      await screen.findByLabelText("Провайдер");

      expect(screen.queryByRole("checkbox", { name: editModelLabel })).not.toBeInTheDocument();
      expect(callsOf(calls, "get_edit_model_consent")).toEqual([]);
    });

    it("shows its own box beside the notebook's and tells the chat it is missing", async () => {
      const calls = mockRealProvider({ allowed: false, problem: null });
      await renderWithDefaultRoot();

      expect(await editModelBox()).not.toBeChecked();
      expect(screen.getByRole("checkbox", { name: "Разрешаю отправлять этот проект в Gemini Notebook" })).toBeChecked();
      expect(callsOf(calls, "get_edit_model_consent")).toContainEqual({ root: "D:\\LivingDocs" });
      expect(proposeButton()).toHaveAccessibleDescription(/отправка в Claude Code не разрешена/);
    });

    it("saves its consent alone when the box is ticked", async () => {
      const calls = mockRealProvider({ allowed: false, problem: null });
      const user = await renderWithDefaultRoot();

      await user.click(await editModelBox());

      await waitFor(async () => expect(await editModelBox()).toBeChecked());
      expect(callsOf(calls, "set_edit_model_consent")).toEqual([{ root: "D:\\LivingDocs", allowed: true }]);
      expect(callsOf(calls, "set_consent")).toEqual([]);
      expect(proposeButton()).not.toHaveAccessibleDescription(/отправка в Claude Code не разрешена/);
    });

    it("keeps the button off without claiming a refusal while its consent is still being read", async () => {
      mockRealProvider(new Promise<ConsentState>(() => {}));
      await renderWithDefaultRoot();
      await screen.findByRole("checkbox", { name: "Разрешаю отправлять этот проект в Gemini Notebook" });

      expect(proposeButton()).toBeDisabled();
      expect(proposeButton()).not.toHaveAccessibleDescription(/отправка в Claude Code не разрешена/);
    });

    it("shows why its consent could not be read", async () => {
      const problem = "Файл .livingdocs.json не читается: ключ «edit_model_upload» повторяется — отправка не разрешена";
      mockRealProvider({ allowed: false, problem });
      await renderWithDefaultRoot();

      expect(await screen.findByText(problem)).toBeInTheDocument();
      expect(await editModelBox()).not.toBeChecked();
    });
  });

  describe("background sync", () => {
    const BACKGROUND_POLL_MS = 5000;
    const backgroundChecks = (calls: Array<{ cmd: string }>) =>
      calls.filter((call) => call.cmd === "last_background_sync").length;

    afterEach(() => {
      vi.useRealTimers();
    });

    const secondsFromNow = (seconds: number) => new Date(Date.now() + seconds * 1000).toISOString();

    /** Opens the window, lets `record` appear (built at that moment), then runs one more poll. */
    async function openThenPollOnce(record: () => BackgroundSync, appearsAfterOpening = true) {
      vi.useFakeTimers({ shouldAdvanceTime: true });
      let current: BackgroundSync | null = appearsAfterOpening ? null : record();
      const calls = mockBackend(() => summary([]), "D:\\LivingDocs", upToDate, fakeSettings, () => null, () => current);
      await renderWithDefaultRoot();
      await waitFor(() => expect(backgroundChecks(calls)).toBeGreaterThan(0));
      await waitFor(() => expect(freshnessChecks(calls)).toBe(1));

      if (appearsAfterOpening) current = record();
      const checksBefore = backgroundChecks(calls);
      await act(() => vi.advanceTimersByTimeAsync(BACKGROUND_POLL_MS));
      vi.useRealTimers();
      await waitFor(() => expect(backgroundChecks(calls)).toBeGreaterThan(checksBefore));
      return calls;
    }

    it("shows a background sync that finished while the window is open and rechecks freshness", async () => {
      const calls = await openThenPollOnce(() => ({
        root: "D:\\LivingDocs",
        finished_at: secondsFromNow(1),
        result: "synced",
        summary: summary([{ name: "Архитектурные решения", kind: "docs", status: "replaced", source_id: "s9" }]),
      }));

      expect(await screen.findByText(/Фоновая синхронизация в \d{2}:\d{2}/)).toBeInTheDocument();
      expect(screen.getByText("изменено 1")).toBeInTheDocument();
      await waitFor(() => expect(freshnessChecks(calls)).toBe(2));
    });

    it("shows a failed background sync as an error", async () => {
      await openThenPollOnce(() => ({
        root: "D:\\LivingDocs",
        finished_at: secondsFromNow(1),
        result: "failed",
        error: { kind: "provider", message: "Блокнот недоступен: нужен вход" },
      }));

      expect(await screen.findByRole("alert")).toHaveTextContent(
        "Фоновая синхронизация не удалась: Блокнот недоступен: нужен вход",
      );
    });

    it("ignores a background sync that finished before the window opened", async () => {
      await openThenPollOnce(
        () => ({
          root: "D:\\LivingDocs",
          finished_at: secondsFromNow(-3600),
          result: "failed",
          error: { kind: "provider", message: "Блокнот недоступен: нужен вход" },
        }),
        false,
      );

      expect(screen.queryByText(/Фоновая синхронизация/)).not.toBeInTheDocument();
      expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    });
  });

  describe("provider", () => {
    const providerSelect = () => screen.findByRole("combobox", { name: "Провайдер" });
    const savedSettings = (calls: Array<{ cmd: string; args: unknown }>) =>
      calls.filter((call) => call.cmd === "save_settings").map((call) => call.args);

    it("switches to the real provider and rechecks freshness", async () => {
      const calls = mockBackend(() => summary([]));
      const user = await renderWithDefaultRoot();
      await waitFor(() => expect(freshnessChecks(calls)).toBe(1));
      expect(await providerSelect()).toHaveValue("fake");
      expect(screen.queryByLabelText("Путь к notebooklm")).not.toBeInTheDocument();

      await user.selectOptions(await providerSelect(), "notebooklm");

      await waitFor(() =>
        expect(savedSettings(calls)).toEqual([{ settings: { provider: "notebooklm", notebooklm_path: null } }]),
      );
      await waitFor(() => expect(freshnessChecks(calls)).toBe(2));
      expect(screen.getByLabelText("Путь к notebooklm")).toBeInTheDocument();
    });

    it("says settings are loading until they arrive", async () => {
      let deliver: (settings: Settings) => void = () => {};
      mockBackend(
        () => summary([]),
        "D:\\LivingDocs",
        upToDate,
        new Promise<Settings>((resolve) => (deliver = resolve)),
      );
      await renderWithDefaultRoot();

      expect(screen.getByText("Загрузка настроек…")).toBeInTheDocument();
      expect(screen.queryByRole("combobox", { name: "Провайдер" })).not.toBeInTheDocument();

      await act(async () => deliver(fakeSettings));

      expect(await providerSelect()).toHaveValue("fake");
      expect(screen.queryByText("Загрузка настроек…")).not.toBeInTheDocument();
    });

    it("holds notebook actions until a provider switch is saved, then syncs with the new provider", async () => {
      let finishSaving: (value: null) => void = () => {};
      const calls = mockBackend(
        () => summary([]),
        "D:\\LivingDocs",
        upToDate,
        fakeSettings,
        () => new Promise<null>((resolve) => (finishSaving = resolve)),
        () => null,
        { allowed: true, problem: null },
      );
      const user = await renderWithDefaultRoot();
      await user.type(screen.getByLabelText("Вопрос"), "Что такое пакет?");
      const askButton = screen.getByRole("button", { name: "Спросить" });
      const infographicButton = await screen.findByRole("button", { name: "Инфографика" });

      await user.selectOptions(await providerSelect(), "notebooklm");

      await waitFor(() => expect(savedSettings(calls)).toHaveLength(1));
      expect(syncButton()).toBeDisabled();
      expect(askButton).toBeDisabled();
      expect(infographicButton).toBeDisabled();
      expect(await providerSelect()).toBeDisabled();

      await act(async () => finishSaving(null));

      await waitFor(() => expect(syncButton()).toBeEnabled());
      expect(askButton).toBeEnabled();
      expect(screen.getByRole("button", { name: "Инфографика" })).toBeEnabled();
      await user.click(syncButton());
      const order = calls.map((call) => call.cmd).filter((cmd) => cmd === "save_settings" || cmd === "sync");
      expect(order).toEqual(["save_settings", "sync"]);
    });

    it("keeps showing the provider in use when saving the choice fails", async () => {
      mockBackend(() => summary([]), "D:\\LivingDocs", upToDate, fakeSettings, () => {
        const error: CommandError = { kind: "internal", message: "Внутренняя ошибка: настройки не сохранены" };
        throw error;
      });
      const user = await renderWithDefaultRoot();

      await user.selectOptions(await providerSelect(), "notebooklm");

      expect(await screen.findByText("Внутренняя ошибка: настройки не сохранены")).toBeInTheDocument();
      expect(await providerSelect()).toHaveValue("fake");
      expect(await providerSelect()).toBeEnabled();
      expect(syncButton()).toBeEnabled();
      expect(screen.queryByLabelText("Путь к notebooklm")).not.toBeInTheDocument();
    });

    it("captions chat questions with the project folder and the provider in use", async () => {
      mockBackend(() => summary([]));
      const user = await renderWithDefaultRoot();
      expect(await providerSelect()).toHaveValue("fake");

      await user.type(screen.getByLabelText("Вопрос"), "Что такое пакет?");
      await user.click(screen.getByRole("button", { name: "Спросить" }));
      expect(await screen.findByText("LivingDocs · Фейковый")).toBeInTheDocument();

      await user.selectOptions(await providerSelect(), "notebooklm");
      await screen.findByLabelText("Путь к notebooklm");
      await user.type(screen.getByLabelText("Вопрос"), "Что такое манифест?");
      await user.click(screen.getByRole("button", { name: "Спросить" }));
      expect(await screen.findByText("LivingDocs · Gemini Notebook")).toBeInTheDocument();
    });

    it("saves the CLI path once the field loses focus", async () => {
      const calls = mockBackend(() => summary([]), "D:\\LivingDocs", upToDate, {
        provider: "notebooklm",
        notebooklm_path: null,
      });
      const user = await renderWithDefaultRoot();
      const path = await screen.findByLabelText("Путь к notebooklm");

      await user.type(path, "C:\\venv\\notebooklm.exe");
      expect(savedSettings(calls)).toEqual([]);
      await user.tab();

      await waitFor(() =>
        expect(savedSettings(calls)).toEqual([
          { settings: { provider: "notebooklm", notebooklm_path: "C:\\venv\\notebooklm.exe" } },
        ]),
      );
    });
  });
});
