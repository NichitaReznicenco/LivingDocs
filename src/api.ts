import { invoke } from "@tauri-apps/api/core";

export type PackageStatus =
  | { status: "added"; source_id: string }
  | { status: "replaced"; source_id: string }
  | { status: "unchanged"; source_id: string }
  | { status: "removed"; reason: string }
  | { status: "skipped"; reason: string }
  | { status: "failed"; reason: string };

export type Freshness = { state: "untracked" | "never_synced" | "up_to_date" | "stale" };

export type PackageSummary = { name: string } & PackageStatus;

export type SyncSummary = {
  project: string;
  packages: PackageSummary[];
};

export type Settings = {
  provider: "fake" | "notebooklm";
  notebooklm_path: string | null;
};

export type CommandError = {
  kind: "root_not_found" | "provider" | "manifest" | "internal";
  message: string;
};

export function defaultProjectRoot(): Promise<string | null> {
  return invoke<string | null>("default_project_root");
}

export function syncProject(root: string): Promise<SyncSummary> {
  return invoke<SyncSummary>("sync", { root });
}

export function getSettings(): Promise<Settings> {
  return invoke<Settings>("get_settings");
}

export function saveSettings(settings: Settings): Promise<void> {
  return invoke<void>("save_settings", { settings });
}

export function notebookFreshness(root: string): Promise<Freshness> {
  return invoke<Freshness>("notebook_freshness", { root });
}

/** Normalizes an invoke rejection: a serialized CommandError or anything else. */
export function errorMessage(error: unknown): string {
  if (typeof error === "object" && error !== null && "message" in error) {
    return String((error as CommandError).message);
  }
  return String(error);
}
