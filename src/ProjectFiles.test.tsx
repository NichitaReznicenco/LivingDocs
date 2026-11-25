import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { mockIPC } from "@tauri-apps/api/mocks";
import { describe, expect, it } from "vitest";

import type { CommandError, DocumentView, PackageFiles } from "./api";
import { ProjectFiles } from "./ProjectFiles";

type FilesHandler = (root: string) => PackageFiles[] | Promise<PackageFiles[]>;

function mockFiles(onFiles: FilesHandler, onOpen?: (path: string) => DocumentView) {
  const calls: string[] = [];
  const opened: string[] = [];
  mockIPC((cmd, args) => {
    if (cmd === "open_file" && onOpen) {
      const path = (args as { path: string }).path;
      opened.push(path);
      return onOpen(path);
    }
    if (cmd !== "project_files") throw new Error(`unexpected command ${cmd}`);
    const root = (args as { root: string }).root;
    calls.push(root);
    return onFiles(root);
  });
  return Object.assign(calls, { opened });
}

const listed: PackageFiles[] = [
  { name: "Обзор проекта", kind: "docs", files: [], state: "skipped", reason: "нет README.md" },
  { name: "Глоссарий домена", kind: "docs", files: ["CONTEXT.md"], state: "in_notebook" },
  {
    name: "Архитектурные решения",
    kind: "docs",
    files: ["docs/adr/0002-app-side-manifest.md", "docs/adr/0001-rust-core.md"],
    state: "changed",
  },
  { name: "Спеки и тикеты", kind: "docs", files: ["docs/issues/015-podcast-button.md"], state: "not_in_notebook" },
  { name: "Описание проекта", kind: "docs", files: ["docs/architecture.md"], state: "in_notebook" },
  { name: "Документация заказчика", kind: "client", files: ["docs/client/project.md"], state: "not_in_notebook" },
  { name: "Код: src", kind: "code", files: ["src/App.tsx", "src/api.ts"], state: "in_notebook" },
];

const fileItem = (path: string) => screen.findByRole("treeitem", { name: path });

describe("ProjectFiles", () => {
  it("shows the files going to the notebook as a folder tree with their kind and where they stand", async () => {
    mockFiles(() => listed);
    render(<ProjectFiles root={"D:\\LivingDocs"} provider="fake" refresh={0} />);

    const glossary = await fileItem("CONTEXT.md");
    expect(within(glossary).getByText("в блокноте")).toBeInTheDocument();
    expect(within(glossary).getByText("док")).toBeInTheDocument();

    const decision = await fileItem("docs/adr/0001-rust-core.md");
    expect(within(decision).getByText("0001-rust-core.md")).toBeInTheDocument();
    expect(within(decision).getByText("изменён — синхронизируйте")).toBeInTheDocument();
    expect(screen.getByText("adr")).toBeInTheDocument();

    expect(within(await fileItem("src/api.ts")).getByText("код")).toBeInTheDocument();

    const requirements = await fileItem("docs/client/project.md");
    expect(within(requirements).getByText("заказчик")).toHaveClass("kind-badge--client");
    expect(within(await fileItem("docs/architecture.md")).getByText("док")).toBeInTheDocument();
    expect(screen.getByText("client")).toBeInTheDocument();

    expect(await fileItem("docs/issues/015-podcast-button.md")).toHaveTextContent("не в блокноте");
    expect(screen.getByText("issues")).toBeInTheDocument();
    expect(screen.queryByRole("group", { name: "Артефакты (вне репо)" })).not.toBeInTheDocument();

    expect(screen.getByText("Обзор проекта — пропущен: нет README.md")).toBeInTheDocument();
  });

  it("shows the files of a failed or skipped package in the tree, marked, beside its reason", async () => {
    mockFiles(() => [
      {
        name: "Архитектурные решения",
        kind: "docs",
        files: ["docs/adr/0002-bad.md"],
        state: "failed",
        reason: "docs/adr/0002-bad.md не в кодировке UTF-8",
      },
      {
        name: "Документация заказчика",
        kind: "client",
        files: ["docs/client/brief.pdf"],
        state: "skipped",
        reason: "docs/client/brief.pdf — не читается как PDF, файл пропущен",
      },
      { name: "Обзор проекта", kind: "docs", files: [], state: "skipped", reason: "нет README.md" },
      { name: "Глоссарий домена", kind: "docs", files: ["CONTEXT.md"], state: "in_notebook" },
    ]);
    render(<ProjectFiles root={"D:\\LivingDocs"} provider="fake" refresh={0} />);

    const failed = await fileItem("docs/adr/0002-bad.md");
    expect(within(failed).getByText("ошибка")).toBeInTheDocument();
    expect(within(failed).getByText("0002-bad.md")).toBeInTheDocument();
    expect(within(failed).queryByRole("button")).not.toBeInTheDocument();
    const skipped = await fileItem("docs/client/brief.pdf");
    expect(within(skipped).getByText("пропущен")).toBeInTheDocument();
    expect(within(skipped).queryByRole("button")).not.toBeInTheDocument();
    expect(within(await fileItem("CONTEXT.md")).getByRole("button")).toBeInTheDocument();
    expect(screen.getAllByRole("treeitem").map((item) => item.getAttribute("aria-label")).sort()).toEqual([
      "CONTEXT.md",
      "docs/adr/0002-bad.md",
      "docs/client/brief.pdf",
    ]);
    expect(screen.getByText("Архитектурные решения — ошибка: docs/adr/0002-bad.md не в кодировке UTF-8")).toBeInTheDocument();
    expect(screen.getByText("Обзор проекта — пропущен: нет README.md")).toBeInTheDocument();
  });

  it("shows a file left out of a built package in its folder, marked and without a button", async () => {
    mockFiles(() => [
      {
        name: "Документация заказчика",
        kind: "client",
        files: ["docs/client/project.md"],
        left_out: ["docs/client/scan.pdf"],
        state: "in_notebook",
      },
    ]);
    render(<ProjectFiles root={"D:\\LivingDocs"} provider="fake" refresh={0} />);

    const scan = await fileItem("docs/client/scan.pdf");
    expect(within(scan).getByText("пропущен")).toBeInTheDocument();
    expect(within(scan).getByText("заказчик")).toBeInTheDocument();
    expect(within(scan).queryByRole("button")).not.toBeInTheDocument();
    const requirements = await fileItem("docs/client/project.md");
    expect(within(requirements).getByText("в блокноте")).toBeInTheDocument();
    expect(within(requirements).getByRole("button")).toBeInTheDocument();
    expect(screen.queryByText(/Документация заказчика — пропущен/)).not.toBeInTheDocument();
  });

  it("opens a file of the tree in the document dialog", async () => {
    const calls = mockFiles(
      () => listed,
      (path) => ({ path, kind: "code", page: null, before: "export function api() {}\n", marked: null, after: "" }),
    );
    const user = userEvent.setup();
    render(<ProjectFiles root={"D:\\LivingDocs"} provider="fake" refresh={0} />);

    await user.click(within(await fileItem("src/api.ts")).getByRole("button"));

    const dialog = await screen.findByRole("dialog", { name: "src/api.ts" });
    expect(dialog).toHaveTextContent("export function api() {}");
    expect(dialog).not.toHaveTextContent("фрагмент не найден");
    expect(calls.opened).toEqual(["src/api.ts"]);
  });

  it("asks again after a sync and shows the new marks", async () => {
    let synced = false;
    const calls = mockFiles(() =>
      synced ? listed.map((item) => (item.state === "changed" ? { ...item, state: "in_notebook" as const } : item)) : listed,
    );
    const { rerender } = render(<ProjectFiles root={"D:\\LivingDocs"} provider="fake" refresh={0} />);
    expect(within(await fileItem("docs/adr/0001-rust-core.md")).getByText("изменён — синхронизируйте")).toBeInTheDocument();

    synced = true;
    rerender(<ProjectFiles root={"D:\\LivingDocs"} provider="fake" refresh={1} />);

    expect(await within(await fileItem("docs/adr/0001-rust-core.md")).findByText("в блокноте")).toBeInTheDocument();
    expect([...calls]).toEqual(["D:\\LivingDocs", "D:\\LivingDocs"]);
  });

  it("drops the previous folder's files as soon as another folder is typed", async () => {
    mockFiles((root) => (root === "D:\\LivingDocs" ? listed : new Promise(() => {})));
    const { rerender } = render(<ProjectFiles root={"D:\\LivingDocs"} provider="fake" refresh={0} />);
    await fileItem("CONTEXT.md");

    rerender(<ProjectFiles root={"D:\\Other"} provider="fake" refresh={0} />);

    expect(screen.queryByRole("treeitem", { name: "CONTEXT.md" })).not.toBeInTheDocument();
  });

  it("drops the marks of the previous provider as soon as the provider changes", async () => {
    let answered = false;
    mockFiles(() => {
      if (answered) return new Promise(() => {});
      answered = true;
      return listed;
    });
    const { rerender } = render(<ProjectFiles root={"D:\\LivingDocs"} provider="fake" refresh={0} />);
    await fileItem("CONTEXT.md");

    rerender(<ProjectFiles root={"D:\\LivingDocs"} provider="notebooklm" refresh={0} />);

    expect(screen.queryByRole("treeitem", { name: "CONTEXT.md" })).not.toBeInTheDocument();
  });

  it("says when the folder is not found", async () => {
    const missing: CommandError = { kind: "root_not_found", message: "Папка проекта не найдена: D:\\gone" };
    mockFiles(() => Promise.reject(missing));
    render(<ProjectFiles root={"D:\\gone"} provider="fake" refresh={0} />);

    expect(await screen.findByText("Папка проекта не найдена: D:\\gone")).toBeInTheDocument();
    expect(screen.queryByRole("treeitem")).not.toBeInTheDocument();
  });

  it("does not ask without a project folder", async () => {
    const calls = mockFiles(() => listed);
    render(<ProjectFiles root="  " provider="fake" refresh={0} />);

    expect(await screen.findByText("Укажите папку проекта")).toBeInTheDocument();
    expect([...calls]).toEqual([]);
  });
});
