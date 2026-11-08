import { invoke } from "@tauri-apps/api/core";

export type PackageStatus =
  | { status: "synced"; source_id: string }
  | { status: "skipped"; reason: string }
  | { status: "failed"; reason: string };

export type PackageSummary = { name: string } & PackageStatus;

export type SyncSummary = {
  project: string;
  packages: PackageSummary[];
};

export type CommandError = {
  kind: "root_not_found" | "provider" | "internal";
  message: string;
};

export function defaultProjectRoot(): Promise<string | null> {
  return invoke<string | null>("default_project_root");
}

export function syncProject(root: string): Promise<SyncSummary> {
  return invoke<SyncSummary>("sync", { root });
}

/** Normalizes an invoke rejection: a serialized CommandError or anything else. */
export function errorMessage(error: unknown): string {
  if (typeof error === "object" && error !== null && "message" in error) {
    return String((error as CommandError).message);
  }
  return String(error);
}
