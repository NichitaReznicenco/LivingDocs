import { FormEvent, useCallback, useEffect, useRef, useState } from "react";

import {
  BackgroundSync,
  ConsentState,
  PackageStatus,
  PackageSummary,
  Settings,
  SyncSummary,
  defaultProjectRoot,
  errorMessage,
  getConsent,
  getEditModelConsent,
  getSettings,
  isCommandError,
  lastBackgroundSync,
  notebookFreshness,
  saveSettings,
  setConsent,
  setEditModelConsent,
  syncProject,
} from "./api";
import { ChatPanel, EditModelConsent } from "./ChatPanel";
import { KIND_NAMES } from "./kinds";
import { MediaPanel } from "./MediaPanel";
import { ProjectFiles } from "./ProjectFiles";

function statusText(report: PackageSummary): string {
  switch (report.status) {
    case "added":
      return "добавлен";
    case "replaced":
      return "заменён";
    case "unchanged":
      return "без изменений";
    case "removed":
      return `удалён: ${report.reason}`;
    case "skipped":
      return `пропущен: ${report.reason}`;
    case "failed":
      return `ошибка: ${report.reason}`;
  }
}

/** Statuses that carry a reason; the rest show up as notebook marks in the file list. */
const NEEDS_ATTENTION: ReadonlySet<PackageStatus["status"]> = new Set(["removed", "skipped", "failed"]);

/** What the summary says of a package: its reason when its status carries one, then a warning per file it left out. */
function attentionNotes(report: PackageSummary): string[] {
  const reason = NEEDS_ATTENTION.has(report.status) ? [statusText(report)] : [];
  return [...reason, ...(report.warnings ?? []).map((warning) => `предупреждение: ${warning}`)];
}

const TALLY_LABELS: ReadonlyArray<[PackageStatus["status"], string]> = [
  ["added", "добавлено"],
  ["replaced", "изменено"],
  ["unchanged", "без изменений"],
  ["removed", "удалено"],
  ["skipped", "пропущено"],
  ["failed", "с ошибкой"],
];

/** "изменено 1, без изменений 4": only the statuses that occurred, in a fixed order. */
function tally(packages: PackageSummary[]): string {
  return TALLY_LABELS.map(([status, label]) => [label, packages.filter((p) => p.status === status).length] as const)
    .filter(([, count]) => count > 0)
    .map(([label, count]) => `${label} ${count}`)
    .join(", ");
}

/**
 * Tracks whether the notebook is stale; only the latest check may update the result.
 * `problem` is a damaged manifest with the folder it was found for, cleared by the next successful
 * check. Other failures stay quiet: checks run on focus while a path may be half typed, and a
 * sync reports them anyway.
 */
function useStaleNotebook() {
  const [stale, setStale] = useState(false);
  const [problem, setProblem] = useState<{ root: string; message: string } | null>(null);
  const latestCheck = useRef(0);

  const check = useCallback((root: string) => {
    const trimmed = root.trim();
    if (trimmed === "") return;
    const id = ++latestCheck.current;
    notebookFreshness(trimmed)
      .then((freshness) => {
        if (id !== latestCheck.current) return;
        setStale(freshness.state === "stale");
        setProblem(null);
      })
      .catch((failure) => {
        if (id !== latestCheck.current) return;
        setStale(false);
        setProblem(isCommandError(failure, "manifest") ? { root: trimmed, message: errorMessage(failure) } : null);
      });
  }, []);

  return { stale, problem, check };
}

const CONSENT_LABEL = "Разрешаю отправлять этот проект в Gemini Notebook";
const NO_CONSENT_HINT = "Синхронизация недоступна: отправка в Gemini Notebook не разрешена для этого проекта.";
const EDIT_MODEL_CONSENT_LABEL = "Разрешаю отправлять этот проект в Claude Code (Anthropic)";

type ConsentApi = {
  read: (root: string) => Promise<ConsentState>;
  write: (root: string, allowed: boolean) => Promise<ConsentState>;
};

const NOTEBOOK_CONSENT: ConsentApi = { read: getConsent, write: setConsent };
const EDIT_MODEL_CONSENT: ConsentApi = { read: getEditModelConsent, write: setEditModelConsent };

/**
 * One of the project's upload consents, asked only for the real provider: the fake one sends nothing
 * anywhere. `consent` is null until the answer for the folder now typed has come, so nothing is ever sent
 * on another folder's consent. Only the latest request may update the result.
 */
function useConsent(root: string, provider: Settings["provider"] | null, { read, write }: ConsentApi) {
  const [answer, setAnswer] = useState<{ root: string; state: ConsentState } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const latest = useRef(0);
  const needed = provider === "notebooklm";

  useEffect(() => {
    const id = ++latest.current;
    setError(null);
    if (!needed || root === "") return;
    read(root)
      .then((state) => {
        if (id === latest.current) setAnswer({ root, state });
      })
      .catch(() => {
        if (id === latest.current) setAnswer(null);
      });
  }, [root, needed, read]);

  async function change(allowed: boolean) {
    const id = ++latest.current;
    setError(null);
    setSaving(true);
    try {
      const state = await write(root, allowed);
      if (id === latest.current) setAnswer({ root, state });
    } catch (failure) {
      if (id === latest.current) setError(errorMessage(failure));
    } finally {
      setSaving(false);
    }
  }

  const consent = answer !== null && answer.root === root ? answer.state : null;
  return { needed, consent, error, saving, change };
}

const BACKGROUND_POLL_MS = 5000;

function clockTime(isoTime: string): string {
  return new Date(isoTime).toLocaleTimeString("ru-RU", { hour: "2-digit", minute: "2-digit" });
}

/**
 * Polls for syncs run without a window (the `Stop` hook): at once for each folder, then every
 * few seconds and on focus. A record reaches `onRecord` with the folder it was polled for, and
 * only if it finished after the window opened and after what the window last showed for that
 * folder. `markShown` records a sync made in the window, so an older background run never covers it.
 */
function useBackgroundSync(root: string, onRecord: (root: string, record: BackgroundSync) => void) {
  const onRecordRef = useRef(onRecord);
  onRecordRef.current = onRecord;
  const openedAt = useRef(Date.now());
  const shownAt = useRef(new Map<string, number>());

  const markShown = useCallback((shownRoot: string) => {
    shownAt.current.set(shownRoot, Date.now());
  }, []);

  useEffect(() => {
    if (root === "") return;
    let cancelled = false;
    const poll = () => {
      lastBackgroundSync(root)
        .then((record) => {
          if (!record || cancelled) return;
          const finishedAt = Date.parse(record.finished_at);
          if (!(finishedAt > (shownAt.current.get(root) ?? openedAt.current))) return;
          shownAt.current.set(root, finishedAt);
          onRecordRef.current(root, record);
        })
        .catch(() => {});
    };
    poll();
    const timer = window.setInterval(poll, BACKGROUND_POLL_MS);
    window.addEventListener("focus", poll);
    return () => {
      cancelled = true;
      window.clearInterval(timer);
      window.removeEventListener("focus", poll);
    };
  }, [root]);

  return markShown;
}

/**
 * Provider choice; the path is saved on blur so typing does not write settings per keystroke.
 * `onProvider` hears the provider in use: once loaded and after every kept change.
 * `onSaving` brackets every write, so notebook actions wait for the provider they will use; the
 * form itself is locked meanwhile, so two writes never overlap.
 */
function ProviderSettings({
  onSaved,
  onProvider,
  onSaving,
}: {
  onSaved: () => void;
  onProvider: (provider: Settings["provider"]) => void;
  onSaving: (saving: boolean) => void;
}) {
  const [settings, setSettings] = useState<Settings | null>(null);
  const [path, setPath] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const savingNow = useRef(false);

  useEffect(() => {
    let cancelled = false;
    getSettings()
      .then((loaded) => {
        if (cancelled) return;
        setSettings(loaded);
        setPath(loaded.notebooklm_path ?? "");
        onProvider(loaded.provider);
      })
      .catch((failure) => {
        if (!cancelled) setError(errorMessage(failure));
      });
    return () => {
      cancelled = true;
    };
  }, []);

  if (!settings) {
    return error ? (
      <p className="error">{error}</p>
    ) : (
      <p className="settings-loading">Загрузка настроек…</p>
    );
  }

  /** Applied only once the backend has kept it, so the form never shows a provider not in use. */
  async function save(next: Settings) {
    if (savingNow.current) return;
    savingNow.current = true;
    setError(null);
    setSaving(true);
    onSaving(true);
    try {
      await saveSettings(next);
      setSettings(next);
      onProvider(next.provider);
      onSaved();
    } catch (failure) {
      setError(errorMessage(failure));
    } finally {
      savingNow.current = false;
      setSaving(false);
      onSaving(false);
    }
  }

  function savePath() {
    const trimmed = path.trim() || null;
    if (settings && trimmed !== settings.notebooklm_path) void save({ ...settings, notebooklm_path: trimmed });
  }

  return (
    <div className="provider-settings">
      <label htmlFor="provider">Провайдер</label>
      <select
        id="provider"
        value={settings.provider}
        disabled={saving}
        onChange={(event) => void save({ ...settings, provider: event.currentTarget.value as Settings["provider"] })}
      >
        <option value="fake">Фейковый (без сети)</option>
        <option value="notebooklm">Gemini Notebook (notebooklm-py)</option>
      </select>
      {settings.provider === "notebooklm" && (
        <>
          <label htmlFor="notebooklm-path">Путь к notebooklm</label>
          <input
            id="notebooklm-path"
            value={path}
            disabled={saving}
            onChange={(event) => setPath(event.currentTarget.value)}
            onBlur={savePath}
            placeholder="пусто — искать notebooklm в PATH"
            spellCheck={false}
          />
        </>
      )}
      {error && <p className="error">{error}</p>}
    </div>
  );
}

export function SyncPanel() {
  const [root, setRoot] = useState("");
  const [busy, setBusy] = useState(false);
  /** The summary with the folder it was synced from; shown only while that folder is typed. */
  /** `background` is when the `Stop` hook finished it; absent for a sync made in the window. */
  const [synced, setSynced] = useState<{ root: string; summary: SyncSummary; background?: string } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [provider, setProvider] = useState<Settings["provider"] | null>(null);
  const [savingSettings, setSavingSettings] = useState(false);
  const [filesRefresh, setFilesRefresh] = useState(0);
  const refreshFiles = () => setFilesRefresh((current) => current + 1);
  const { stale, problem: freshnessProblem, check } = useStaleNotebook();
  const rootRef = useRef(root);
  rootRef.current = root;
  const consent = useConsent(root.trim(), provider, NOTEBOOK_CONSENT);
  const noConsent = consent.needed && consent.consent?.allowed !== true;
  const editModelConsent = useConsent(root.trim(), provider, EDIT_MODEL_CONSENT);
  const editModelConsentState: EditModelConsent = !editModelConsent.needed
    ? "given"
    : editModelConsent.consent === null
      ? "unknown"
      : editModelConsent.consent.allowed
        ? "given"
        : "missing";
  const showNoConsentHint = consent.needed && consent.consent?.allowed === false && root.trim() !== "";
  const markShown = useBackgroundSync(root.trim(), (polledRoot, record) => {
    if (record.result === "synced") {
      setError(null);
      setSynced({ root: polledRoot, summary: record.summary, background: record.finished_at });
    } else {
      setSynced(null);
      setError(`Фоновая синхронизация не удалась: ${record.error.message}`);
    }
    check(polledRoot);
    refreshFiles();
  });

  useEffect(() => {
    let cancelled = false;
    defaultProjectRoot()
      .then((found) => {
        if (cancelled || !found) return;
        setRoot((current) => current || found);
        check(rootRef.current || found);
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [check]);

  useEffect(() => {
    const recheck = () => check(rootRef.current);
    window.addEventListener("focus", recheck);
    return () => window.removeEventListener("focus", recheck);
  }, [check]);

  async function handleSubmit(event: FormEvent) {
    event.preventDefault();
    if (savingSettings || noConsent) return;
    setBusy(true);
    setError(null);
    setSynced(null);
    const syncedRoot = root.trim();
    try {
      setSynced({ root: syncedRoot, summary: await syncProject(syncedRoot) });
    } catch (failure) {
      setError(errorMessage(failure));
    } finally {
      markShown(syncedRoot);
      setBusy(false);
      check(root);
      refreshFiles();
    }
  }

  const shown = synced !== null && synced.root === root.trim() ? synced : null;
  const summary = shown?.summary ?? null;
  const attention = summary?.packages.filter((report) => attentionNotes(report).length > 0) ?? [];
  const manifestProblem =
    freshnessProblem !== null && freshnessProblem.root === root.trim() && freshnessProblem.message !== error
      ? freshnessProblem.message
      : null;

  return (
    <div className="app">
      <aside className="sidebar" aria-label="Проект">
        <h1>LivingDocs</h1>
        <form className="sync-form" onSubmit={handleSubmit}>
          <label htmlFor="project-root">Папка проекта</label>
          <div className="row">
            <input
              id="project-root"
              value={root}
              onChange={(event) => setRoot(event.currentTarget.value)}
              placeholder="D:\\projects\\my-app"
              spellCheck={false}
            />
            <button
              type="submit"
              disabled={busy || savingSettings || noConsent || root.trim() === ""}
              aria-describedby={showNoConsentHint ? "no-consent-hint" : undefined}
            >
              {busy ? "Синхронизация…" : "Синхронизировать"}
            </button>
          </div>
          {consent.needed && root.trim() !== "" && (
            <div className="consent">
              <label>
                <input
                  type="checkbox"
                  checked={consent.consent?.allowed === true}
                  disabled={consent.consent === null || consent.saving || busy}
                  onChange={(event) => void consent.change(event.currentTarget.checked)}
                />
                {CONSENT_LABEL}
              </label>
              {showNoConsentHint && (
                <p id="no-consent-hint" className="hint">
                  {NO_CONSENT_HINT}
                </p>
              )}
              {consent.consent?.problem && (
                <p role="alert" className="error">
                  {consent.consent.problem}
                </p>
              )}
              {consent.error && (
                <p role="alert" className="error">
                  {consent.error}
                </p>
              )}
              <label>
                <input
                  type="checkbox"
                  checked={editModelConsent.consent?.allowed === true}
                  disabled={editModelConsent.consent === null || editModelConsent.saving}
                  onChange={(event) => void editModelConsent.change(event.currentTarget.checked)}
                />
                {EDIT_MODEL_CONSENT_LABEL}
              </label>
              {editModelConsent.consent?.problem && (
                <p role="alert" className="error">
                  {editModelConsent.consent.problem}
                </p>
              )}
              {editModelConsent.error && (
                <p role="alert" className="error">
                  {editModelConsent.error}
                </p>
              )}
            </div>
          )}
        </form>

        <ProviderSettings
          onSaved={() => check(rootRef.current)}
          onProvider={setProvider}
          onSaving={setSavingSettings}
        />

        {stale && (
          <p role="status" className="stale">
            Блокнот устарел: в репозитории есть коммиты новее последней синхронизации.
          </p>
        )}

        {manifestProblem && (
          <p role="alert" className="error">
            {manifestProblem}
          </p>
        )}

        {error && (
          <p role="alert" className="error">
            {error}
          </p>
        )}

        {summary && (
          <section aria-label="Итог синхронизации">
            <h2>Проект {summary.project}</h2>
            {shown?.background && <p className="background">Фоновая синхронизация в {clockTime(shown.background)}</p>}
            {summary.packages.length > 0 && <p className="tally">{tally(summary.packages)}</p>}
            {attention.length > 0 && (
              <ul className="packages">
                {attention.map((report) => (
                  <li key={report.name} className={`package package--${report.status}`}>
                    <span className={`kind-badge kind-badge--${report.kind}`}>{KIND_NAMES[report.kind]}</span> {report.name} —{" "}
                    {attentionNotes(report).join("; ")}
                  </li>
                ))}
              </ul>
            )}
          </section>
        )}

        <ProjectFiles root={root} provider={provider} refresh={filesRefresh} />
      </aside>

      <main className="conversation">
        <ChatPanel
          root={root}
          provider={provider}
          blocked={savingSettings}
          syncing={busy}
          consentMissing={noConsent}
          editModelConsent={editModelConsentState}
          onDocumentWritten={refreshFiles}
        />
      </main>

      <aside className="studio" aria-label="Студия">
        <MediaPanel root={root} provider={provider} blocked={savingSettings} />
      </aside>
    </div>
  );
}
