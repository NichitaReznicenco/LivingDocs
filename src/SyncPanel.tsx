import { FormEvent, useCallback, useEffect, useRef, useState } from "react";

import {
  PackageStatus,
  PackageSummary,
  SyncSummary,
  defaultProjectRoot,
  errorMessage,
  notebookFreshness,
  syncProject,
} from "./api";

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

export function SyncPanel() {
  const [root, setRoot] = useState("");
  const [busy, setBusy] = useState(false);
  const [summary, setSummary] = useState<SyncSummary | null>(null);
  const [error, setError] = useState<string | null>(null);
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
    setSummary(null);
    try {
      setSummary(await syncProject(root.trim()));
    } catch (failure) {
      setError(errorMessage(failure));
    } finally {
      setBusy(false);
      check(root);
    }
  }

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
    </main>
  );
}
