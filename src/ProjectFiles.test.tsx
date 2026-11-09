import { render, screen, within } from "@testing-library/react";
import { mockIPC } from "@tauri-apps/api/mocks";
import { describe, expect, it } from "vitest";

import type { CommandError, PackageFiles } from "./api";
import { ProjectFiles } from "./ProjectFiles";

type FilesHandler = (root: string) => PackageFiles[] | Promise<PackageFiles[]>;

function mockFiles(onFiles: FilesHandler) {
  const calls: string[] = [];
  mockIPC((cmd, args) => {
    if (cmd !== "project_files") throw new Error(`unexpected command ${cmd}`);
    const root = (args as { root: string }).root;
    calls.push(root);
    return onFiles(root);
  });
  return calls;
}

const listed: PackageFiles[] = [
  { name: "Обзор проекта", files: [], state: "skipped", reason: "нет README.md" },
  { name: "Глоссарий домена", files: ["CONTEXT.md"], state: "in_notebook" },
  {
    name: "Архитектурные решения",
    files: ["docs/adr/0002-app-side-manifest.md", "docs/adr/0001-rust-core.md"],
    state: "changed",
  },
  { name: "Спеки и тикеты", files: ["issues/015-podcast-button.md"], state: "not_in_notebook" },
];

const packageItem = (name: string) => screen.findByRole("listitem", { name });

describe("ProjectFiles", () => {
  it("lists every package with its files and where it stands, without a sync", async () => {
    mockFiles(() => listed);
    render(<ProjectFiles root={"D:\\LivingDocs"} provider="fake" refresh={0} />);

    const glossary = await packageItem("Глоссарий домена");
    expect(within(glossary).getByText("CONTEXT.md")).toBeInTheDocument();
    expect(within(glossary).getByText("в блокноте")).toBeInTheDocument();

    const decisions = await packageItem("Архитектурные решения");
    expect(within(decisions).getByText("docs/adr/0001-rust-core.md")).toBeInTheDocument();
    expect(within(decisions).getByText("изменён — синхронизируйте")).toBeInTheDocument();

    expect(within(await packageItem("Спеки и тикеты")).getByText("не в блокноте")).toBeInTheDocument();
    expect(within(await packageItem("Обзор проекта")).getByText("пропущен: нет README.md")).toBeInTheDocument();
  });

  it("asks again after a sync and shows the new marks", async () => {
    let synced = false;
    const calls = mockFiles(() =>
      synced ? listed.map((item) => (item.state === "changed" ? { ...item, state: "in_notebook" as const } : item)) : listed,
    );
    const { rerender } = render(<ProjectFiles root={"D:\\LivingDocs"} provider="fake" refresh={0} />);
    expect(within(await packageItem("Архитектурные решения")).getByText("изменён — синхронизируйте")).toBeInTheDocument();

    synced = true;
    rerender(<ProjectFiles root={"D:\\LivingDocs"} provider="fake" refresh={1} />);

    expect(await within(await packageItem("Архитектурные решения")).findByText("в блокноте")).toBeInTheDocument();
    expect(calls).toEqual(["D:\\LivingDocs", "D:\\LivingDocs"]);
  });

  it("says when the folder is not found", async () => {
    const missing: CommandError = { kind: "root_not_found", message: "Папка проекта не найдена: D:\\gone" };
    mockFiles(() => Promise.reject(missing));
    render(<ProjectFiles root={"D:\\gone"} provider="fake" refresh={0} />);

    expect(await screen.findByText("Папка проекта не найдена: D:\\gone")).toBeInTheDocument();
    expect(screen.queryByRole("listitem")).not.toBeInTheDocument();
  });

  it("does not ask without a project folder", async () => {
    const calls = mockFiles(() => listed);
    render(<ProjectFiles root="  " provider="fake" refresh={0} />);

    expect(await screen.findByText("Укажите папку проекта")).toBeInTheDocument();
    expect(calls).toEqual([]);
  });
});
