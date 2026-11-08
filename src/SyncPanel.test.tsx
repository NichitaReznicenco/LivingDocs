import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { mockIPC } from "@tauri-apps/api/mocks";
import { describe, expect, it } from "vitest";

import type { CommandError, SyncSummary } from "./api";
import { SyncPanel } from "./SyncPanel";

type SyncHandler = (root: string) => SyncSummary | Promise<SyncSummary>;

function mockBackend(onSync: SyncHandler, defaultRoot: string | null = "D:\\LivingDocs") {
  const calls: Array<{ cmd: string; args: unknown }> = [];
  mockIPC((cmd, args) => {
    calls.push({ cmd, args });
    if (cmd === "default_project_root") return defaultRoot;
    if (cmd === "sync") return onSync((args as { root: string }).root);
    throw new Error(`unexpected command ${cmd}`);
  });
  return calls;
}

const syncButton = () => screen.getByRole("button", { name: "Синхронизировать" });

async function syncWithDefaultRoot() {
  const user = userEvent.setup();
  render(<SyncPanel />);
  await waitFor(() => expect(screen.getByLabelText("Папка проекта")).toHaveValue("D:\\LivingDocs"));
  await user.click(syncButton());
  return user;
}

const summary = (packages: SyncSummary["packages"]): SyncSummary => ({ project: "LivingDocs", packages });

describe("SyncPanel", () => {
  it("syncs the default project root and shows the glossary as synced", async () => {
    const calls = mockBackend(() =>
      summary([{ name: "Глоссарий домена", status: "synced", source_id: "fake-source-2" }]),
    );

    await syncWithDefaultRoot();

    const item = await screen.findByRole("listitem");
    expect(item).toHaveTextContent("Глоссарий домена");
    expect(item).toHaveTextContent("синхронизирован");
    expect(calls).toContainEqual({ cmd: "sync", args: { root: "D:\\LivingDocs" } });
  });

  it("shows a skipped package with its reason", async () => {
    mockBackend(() => summary([{ name: "Глоссарий домена", status: "skipped", reason: "нет CONTEXT.md" }]));

    await syncWithDefaultRoot();

    expect(await screen.findByRole("listitem")).toHaveTextContent("Глоссарий домена — пропущен: нет CONTEXT.md");
  });

  it("shows a failed package with its reason", async () => {
    mockBackend(() =>
      summary([{ name: "Глоссарий домена", status: "failed", reason: "CONTEXT.md не в кодировке UTF-8" }]),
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
});
