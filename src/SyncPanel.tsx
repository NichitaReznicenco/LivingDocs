import { FormEvent, useCallback, useEffect, useRef, useState } from "react";

import {
  PackageStatus,
  PackageSummary,
  Settings,
  SyncSummary,
  defaultProjectRoot,
  errorMessage,
  getSettings,
  notebookFreshness,
  saveSettings,
  syncProject,
} from "./api";
import { ChatPanel } from "./ChatPanel";
import { InfographicPanel } from "./InfographicPanel";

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

/** Tracks whether the notebook is stale; only the latest check may update the flag. */
function useStaleNotebook() {
  const [stale, setStale] = useState(false);
  const latestCheck = useRef(0);

  const check = useCallback((root: string) => {
    const trimmed = root.trim();
    if (trimmed === "") return;
    const id = ++latestCheck.current;
    notebookFreshness(trimmed)
      .then((freshness) => {
        if (id === latestCheck.current) setStale(freshness.state === "stale");
      })
      .catch(() => {
        if (id === latestCheck.current) setStale(false);
      });
  }, []);

  return { stale, check };
}

/**
 * Provider choice; the path is saved on blur so typing does not write settings per keystroke.
 * `onProvider` hears the provider in use: once loaded and after every kept change.
 */
function ProviderSettings({
  onSaved,
  onProvider,
}: {
  onSaved: () => void;
  onProvider: (provider: Settings["provider"]) => void;
}) {
  const [settings, setSettings] = useState<Settings | null>(null);
  const [path, setPath] = useState("");
  const [error, setError] = useState<string | null>(null);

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
    return error ? <p className="error">{error}</p> : null;
  }

  /** Applied only once the backend has kept it, so the form never shows a provider not in use. */
  async function save(next: Settings) {
    setError(null);
    try {
      await saveSettings(next);
      setSettings(next);
      onProvider(next.provider);
      onSaved();
    } catch (failure) {
      setError(errorMessage(failure));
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
  const [synced, setSynced] = useState<{ root: string; summary: SyncSummary } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [provider, setProvider] = useState<Settings["provider"] | null>(null);
  const { stale, check } = useStaleNotebook();
  const rootRef = useRef(root);
  rootRef.current = root;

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
    setBusy(true);
    setError(null);
    setSynced(null);
    const syncedRoot = root.trim();
    try {
      setSynced({ root: syncedRoot, summary: await syncProject(syncedRoot) });
    } catch (failure) {
      setError(errorMessage(failure));
    } finally {
      setBusy(false);
      check(root);
    }
  }

  const summary = synced !== null && synced.root === root.trim() ? synced.summary : null;

  return (
    <main className="panel">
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
          <button type="submit" disabled={busy || root.trim() === ""}>
            {busy ? "Синхронизация…" : "Синхронизировать"}
          </button>
        </div>
      </form>

      <ProviderSettings onSaved={() => check(rootRef.current)} onProvider={setProvider} />

      {stale && (
        <p role="status" className="stale">
          Блокнот устарел: в репозитории есть коммиты новее последней синхронизации.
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
          {summary.packages.length > 0 && <p className="tally">{tally(summary.packages)}</p>}
          <ul className="packages">
            {summary.packages.map((report) => (
              <li key={report.name} className={`package package--${report.status}`}>
                {report.name} — {statusText(report)}
              </li>
            ))}
          </ul>
        </section>
      )}

      <ChatPanel root={root} provider={provider} />

      <InfographicPanel root={root} provider={provider} />
    </main>
  );
}
