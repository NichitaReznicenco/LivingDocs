import { FormEvent, useEffect, useState } from "react";

import { PackageSummary, SyncSummary, defaultProjectRoot, errorMessage, syncProject } from "./api";

function statusText(report: PackageSummary): string {
  switch (report.status) {
    case "synced":
      return "синхронизирован";
    case "skipped":
      return `пропущен: ${report.reason}`;
    case "failed":
      return `ошибка: ${report.reason}`;
  }
}

export function SyncPanel() {
  const [root, setRoot] = useState("");
  const [busy, setBusy] = useState(false);
  const [summary, setSummary] = useState<SyncSummary | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    defaultProjectRoot()
      .then((found) => {
        if (!cancelled && found) setRoot((current) => current || found);
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, []);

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

      {error && (
        <p role="alert" className="error">
          {error}
        </p>
      )}

      {summary && (
        <section aria-label="Итог синхронизации">
          <h2>Проект {summary.project}</h2>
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
