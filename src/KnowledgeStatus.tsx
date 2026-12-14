import { useEffect, useRef, useState } from "react";

import { KnowledgeStatus as Status, PackageStatus, PackageSummary } from "./api";
import { KIND_NAMES } from "./kinds";

/**
 * What the window shows: the app's states, and for a window gone on without the notebook `login_expired` (the session
 * expired) or `login_needed` (the login could not be checked, or there is no `notebooklm`).
 */
export type ShownStatus = Omit<Status, "state"> & { state: Status["state"] | "login_expired" | "login_needed" };

const STATE_TEXT: Record<ShownStatus["state"], string> = {
  idle: "Знания ещё не отправлены",
  marking: "Размечаю слои…",
  syncing: "Обновляю знания…",
  fresh: "Знания актуальны",
  not_sent: "Знания не отправляются — разрешить",
  failed: "Знания не обновились",
  login_expired: "Знания не обновляются — вход истёк",
  login_needed: "Знания не обновляются — нужен вход",
};

const EXPLAINER =
  "LivingDocs сам отправляет изменённые документы и код в блокнот, чтобы ответы опирались на свежую версию проекта";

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

function clockTime(isoTime: string): string {
  return new Date(isoTime).toLocaleTimeString("ru-RU", { hour: "2-digit", minute: "2-digit" });
}

/**
 * The knowledge status in the chat header, beside it how many files each layer got when the layers were marked since
 * the project was opened, or how many files wait for a layer, leading to the layers in the project settings
 * (`onLayers`). A click opens what the last sync did: when it finished, the tally, the
 * packages and files that need attention, why it failed and the console of every package. Without the notebook
 * consent the click leads to the project settings (`onAllow`) instead; without the login, to the login (`onLogin`).
 */
export function KnowledgeStatus({
  status,
  onAllow,
  onLogin,
  onLayers,
}: {
  status: ShownStatus | null;
  onAllow: () => void;
  onLogin: () => void;
  onLayers: () => void;
}) {
  const [open, setOpen] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  const state = status?.state ?? "idle";
  const leadsTo = state === "not_sent" ? onAllow : state === "login_expired" || state === "login_needed" ? onLogin : null;
  const leadsAway = leadsTo !== null;

  useEffect(() => {
    if (!open) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") setOpen(false);
    };
    const onDown = (event: MouseEvent) => {
      if (root.current && !root.current.contains(event.target as Node)) setOpen(false);
    };
    document.addEventListener("keydown", onKey);
    document.addEventListener("mousedown", onDown);
    return () => {
      document.removeEventListener("keydown", onKey);
      document.removeEventListener("mousedown", onDown);
    };
  }, [open]);

  useEffect(() => {
    if (leadsAway) setOpen(false);
  }, [leadsAway]);

  const layers = status?.layers;
  const unmarked = status?.unmarked_files ?? 0;
  const summary = status?.summary ?? null;
  const attention = summary?.packages.filter((report) => attentionNotes(report).length > 0) ?? [];

  return (
    <div className="knowledge" ref={root}>
      {unmarked > 0 && (
        <button type="button" className="knowledge-unmarked" onClick={onLayers}>
          Не размечено файлов: {unmarked}
        </button>
      )}
      {unmarked === 0 && layers?.state === "marked" && (
        <span role="status" className="knowledge-layers">
          Заказчик: {layers.client}, техдок: {layers.docs}, код: {layers.code}
        </span>
      )}
      <button
        type="button"
        className={`knowledge-button knowledge-button--${state}`}
        title={EXPLAINER}
        aria-expanded={leadsAway ? undefined : open}
        onClick={() => (leadsTo ? leadsTo() : setOpen((current) => !current))}
      >
        {state === "syncing" || state === "marking" ? (
          <svg aria-hidden="true" className="spin" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round">
            <path d="M21 12a9 9 0 1 1-6.2-8.6" />
          </svg>
        ) : (
          <span aria-hidden="true" className="knowledge-dot" />
        )}
        {STATE_TEXT[state]}
      </button>
      {open && (
        <div role="dialog" aria-label="Синхронизация знаний" className="knowledge-panel">
          <p className="knowledge-explainer">{EXPLAINER}.</p>
          {status?.finished_at ? (
            <p className="knowledge-when">Последняя синхронизация: {clockTime(status.finished_at)}</p>
          ) : (
            <p className="knowledge-when">Синхронизаций ещё не было.</p>
          )}
          {status?.error && (
            <p role="alert" className="error">
              {status.error.message}
            </p>
          )}
          {summary && summary.packages.length > 0 && <p className="tally">{tally(summary.packages)}</p>}
          {attention.length > 0 && (
            <ul className="packages" aria-label="Требуют внимания">
              {attention.map((report) => (
                <li key={report.name} className={`package package--${report.status}`}>
                  <span className={`kind-badge kind-badge--${report.kind}`}>{KIND_NAMES[report.kind]}</span> {report.name} —{" "}
                  {attentionNotes(report).join("; ")}
                </li>
              ))}
            </ul>
          )}
          {summary && summary.packages.length > 0 && (
            <>
              <h3 className="knowledge-console-title">Консоль</h3>
              <ul className="knowledge-console" aria-label="Консоль">
                {summary.packages.map((report) => (
                  <li key={report.name} className={`package--${report.status}`}>
                    {report.name} — {statusText(report)}
                  </li>
                ))}
              </ul>
            </>
          )}
        </div>
      )}
    </div>
  );
}
