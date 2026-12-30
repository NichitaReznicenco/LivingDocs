import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { mockIPC } from "@tauri-apps/api/mocks";
import { afterEach, describe, expect, it } from "vitest";

import type { AnswerSource, CommandError, DocumentView, FileMark, PackageFiles } from "./api";
import { ProjectFiles } from "./ProjectFiles";

type FilesHandler = (root: string) => PackageFiles[] | Promise<PackageFiles[]>;

function mockFiles(
  onFiles: FilesHandler,
  onOpen?: (path: string) => DocumentView,
  changed: string[] | (() => string[]) = [],
  layers?: FileMark[],
) {
  const calls: string[] = [];
  const opened: string[] = [];
  const changedCalls: string[] = [];
  mockIPC((cmd, args) => {
    if (cmd === "project_layers" && layers) return layers;
    if (cmd === "open_file" && onOpen) {
      const path = (args as { path: string }).path;
      opened.push(path);
      return onOpen(path);
    }
    if (cmd === "changed_files") {
      changedCalls.push((args as { root: string }).root);
      return typeof changed === "function" ? changed() : changed;
    }
    if (cmd !== "project_files") throw new Error(`unexpected command ${cmd}`);
    const root = (args as { root: string }).root;
    calls.push(root);
    return onFiles(root);
  });
  return Object.assign(calls, { opened, changedCalls });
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
    expect(glossary).not.toHaveTextContent("в блокноте");
    expect(glossary).toHaveAttribute("title", "Техническая документация");
    expect(glossary.querySelector(".tree-dot")).toHaveClass("tree-dot--docs");

    const decision = await fileItem("docs/adr/0001-rust-core.md");
    expect(within(decision).getByText("0001-rust-core.md")).toBeInTheDocument();
    expect(within(decision).getByText("изменён")).toBeInTheDocument();
    expect(screen.getByText("adr")).toBeInTheDocument();

    expect(await fileItem("src/api.ts")).toHaveAttribute("title", "Код");
    expect(screen.queryByText("в блокноте")).not.toBeInTheDocument();

    const requirements = await fileItem("docs/client/project.md");
    expect(requirements.querySelector(".tree-dot")).toHaveClass("tree-dot--client");
    expect(requirements).toHaveAttribute("title", "Документация заказчика");
    expect(screen.getByText("client")).toBeInTheDocument();

    expect(await fileItem("docs/issues/015-podcast-button.md")).toHaveTextContent("не в блокноте");
    expect(screen.getByText("issues")).toBeInTheDocument();
    expect(screen.queryByRole("group", { name: "Артефакты (вне репо)" })).not.toBeInTheDocument();
  });

  it("shows the files of a failed or skipped package in the tree, marked, and says only why one failed", async () => {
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
    expect(screen.queryByText(/— пропущен:/)).not.toBeInTheDocument();
  });

  it("says what to add when the folder holds nothing for the notebook", async () => {
    mockFiles(() => [
      { name: "Обзор проекта", kind: "docs", files: [], state: "skipped", reason: "нет README.md" },
      { name: "История разработки", kind: "docs", files: [], state: "skipped", reason: "нет журналов в docs/journal" },
    ]);
    render(<ProjectFiles root={SHOWN} provider="fake" refresh={0} />);

    expect(await screen.findByText("Файлов пока нет")).toBeInTheDocument();
    expect(screen.getByText("Добавьте в папку документы или код")).toBeInTheDocument();
    expect(screen.queryByText(/пропущен/)).not.toBeInTheDocument();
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
    expect(scan.querySelector(".tree-dot")).toHaveClass("tree-dot--client");
    expect(within(scan).queryByRole("button")).not.toBeInTheDocument();
    const requirements = await fileItem("docs/client/project.md");
    expect(requirements).not.toHaveTextContent("в блокноте");
    expect(within(requirements).getByRole("button")).toBeInTheDocument();
    expect(screen.queryByText(/Документация заказчика — пропущен/)).not.toBeInTheDocument();
  });

  describe("files waiting for a layer", () => {
    const waiting: FileMark[] = [
      { path: "docs/drafts/onboarding.md", layer: null, by: null },
      { path: "src/new.ts", layer: null, by: null },
      { path: "CONTEXT.md", layer: null, by: null },
      { path: "src/api.ts", layer: "code", by: "claude_code" },
    ];

    it("shows them in their folders, marked as not marked yet, and does not repeat a packaged one", async () => {
      mockFiles(() => listed, undefined, [], waiting);
      render(<ProjectFiles root={"D:\\LivingDocs"} provider="fake" refresh={0} />);

      const draft = await fileItem("docs/drafts/onboarding.md");
      expect(within(draft).getByText("не размечен")).toBeInTheDocument();
      expect(draft.querySelector(".tree-dot")).toHaveClass("tree-dot--unmarked");
      expect(draft).toHaveAttribute("title", "Слой не определён");
      expect(screen.getByText("drafts")).toBeInTheDocument();
      expect(await fileItem("src/new.ts")).toHaveTextContent("не размечен");

      expect(screen.getAllByRole("treeitem", { name: "CONTEXT.md" })).toHaveLength(1);
      expect(await fileItem("CONTEXT.md")).not.toHaveTextContent("не размечен");
      expect(await fileItem("src/api.ts")).not.toHaveTextContent("не размечен");
    });

    it("opens a waiting Markdown file but not waiting code", async () => {
      const calls = mockFiles(
        () => listed,
        (path) => ({ path, kind: "docs", page: null, before: "# Онбординг\n", marked: null, after: "" }),
        [],
        waiting,
      );
      const user = userEvent.setup();
      render(<ProjectFiles root={"D:\\LivingDocs"} provider="fake" refresh={0} />);

      expect(within(await fileItem("src/new.ts")).queryByRole("button")).not.toBeInTheDocument();
      await user.click(within(await fileItem("docs/drafts/onboarding.md")).getByRole("button"));

      expect(await screen.findByRole("dialog", { name: "docs/drafts/onboarding.md" })).toHaveTextContent("Онбординг");
      expect(calls.opened).toEqual(["docs/drafts/onboarding.md"]);
    });

    it("keeps them when every layer is hidden, since they have none", async () => {
      mockFiles(() => listed, undefined, [], waiting);
      const user = userEvent.setup();
      render(<ProjectFiles root={"D:\\LivingDocs"} provider="fake" refresh={0} />);
      await fileItem("src/new.ts");

      await user.click(screen.getByRole("button", { name: "Слои" }));
      const layers = screen.getByRole("group", { name: "Слои" });
      for (const name of ["Документация заказчика", "Техническая документация", "Код"]) {
        await user.click(within(layers).getByRole("checkbox", { name }));
      }

      expect(screen.queryByRole("treeitem", { name: "src/api.ts" })).not.toBeInTheDocument();
      expect(screen.getByRole("treeitem", { name: "src/new.ts" })).toBeInTheDocument();
      expect(screen.getByRole("treeitem", { name: "docs/drafts/onboarding.md" })).toBeInTheDocument();
    });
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
    expect(within(await fileItem("docs/adr/0001-rust-core.md")).getByText("изменён")).toBeInTheDocument();

    synced = true;
    rerender(<ProjectFiles root={"D:\\LivingDocs"} provider="fake" refresh={1} />);

    await waitFor(() => expect(screen.queryByText("изменён")).not.toBeInTheDocument());
    expect(await fileItem("docs/adr/0001-rust-core.md")).not.toHaveTextContent("в блокноте");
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

const SOURCES: AnswerSource[] = [
  { number: 1, path: "src/api.ts", package: "Код: src", kind: "code", lines: [{ from: 1, to: 9 }], footnotes: [1, 2] },
  { number: 2, path: "docs/architecture.md", package: "Описание проекта", kind: "docs", lines: [], footnotes: [3] },
  { number: 3, path: null, package: "Глоссарий домена", kind: null, lines: [], footnotes: [4] },
];

const SHOWN = "D:\\LivingDocs";
const treeItems = () => screen.queryAllByRole("treeitem").map((item) => item.getAttribute("aria-label"));
const segment = (name: string) => screen.getByRole("radio", { name });
const folderItem = (name: string) => screen.getByText(name).closest("li") as HTMLElement;

describe("ProjectFiles tree", () => {
  afterEach(() => {
    localStorage.clear();
  });

  it("counts the files of «Все», «В ответе» and «Изменены» and shows only the chosen ones", async () => {
    mockFiles(() => listed, undefined, ["src/App.tsx", "CONTEXT.md", "gone/deleted.md"]);
    const user = userEvent.setup();
    render(<ProjectFiles root={SHOWN} provider="fake" refresh={0} sources={SOURCES} />);
    await fileItem("CONTEXT.md");

    expect(segment("Все 8")).toBeChecked();
    expect(segment("В ответе 2")).not.toBeChecked();
    expect(segment("Изменены 2")).not.toBeChecked();

    await user.click(segment("В ответе 2"));
    expect(treeItems().sort()).toEqual(["docs/architecture.md", "src/api.ts"]);

    await user.click(segment("Изменены 2"));
    expect(treeItems().sort()).toEqual(["CONTEXT.md", "src/App.tsx"]);
    expect(screen.queryByText("docs")).not.toBeInTheDocument();
  });

  it("says there are no sources when the last answer has none, and shows an empty tree", async () => {
    mockFiles(() => listed);
    const user = userEvent.setup();
    render(<ProjectFiles root={SHOWN} provider="fake" refresh={0} sources={[]} />);
    await fileItem("CONTEXT.md");

    await user.click(segment("В ответе 0"));

    expect(screen.getByText("Источников нет")).toBeInTheDocument();
    expect(screen.getByText("В последнем ответе нет сносок на файлы")).toBeInTheDocument();
    expect(treeItems()).toEqual([]);
    expect(screen.queryByRole("tree", { name: "Дерево файлов" })).not.toBeInTheDocument();
  });

  it("shows an empty «Изменены» without the project's root folder", async () => {
    mockFiles(() => listed, undefined, []);
    const user = userEvent.setup();
    render(<ProjectFiles root={SHOWN} provider="fake" refresh={0} sources={SOURCES} />);
    await fileItem("CONTEXT.md");
    expect(screen.getByText("LivingDocs")).toBeInTheDocument();

    await user.click(segment("Изменены 0"));

    expect(screen.getByText("Изменений нет")).toBeInTheDocument();
    expect(screen.getByText("Всё закоммичено")).toBeInTheDocument();
    expect(screen.queryByText("LivingDocs")).not.toBeInTheDocument();
    expect(screen.queryByRole("tree", { name: "Дерево файлов" })).not.toBeInTheDocument();
  });

  it("marks the answer's files with the number of their source and the folders on the way to them", async () => {
    mockFiles(() => listed);
    render(<ProjectFiles root={SHOWN} provider="fake" refresh={0} sources={SOURCES} />);

    const api = await fileItem("src/api.ts");
    expect(within(api).getByLabelText("Источник 1")).toHaveTextContent("1");
    expect(api).toHaveClass("tree-file--cited");
    const architecture = await fileItem("docs/architecture.md");
    expect(within(architecture).getByLabelText("Источник 2")).toHaveTextContent("2");
    expect(folderItem("src")).toHaveClass("tree-folder--cited");
    expect(folderItem("docs")).toHaveClass("tree-folder--cited");
    expect(folderItem("adr")).not.toHaveClass("tree-folder--cited");
    const other = await fileItem("src/App.tsx");
    expect(other).not.toHaveClass("tree-file--cited");
    expect(within(other).queryByLabelText(/Источник/)).not.toBeInTheDocument();
  });

  it("turns the highlight off and back on, and remembers it", async () => {
    mockFiles(() => listed);
    const user = userEvent.setup();
    const { unmount } = render(<ProjectFiles root={SHOWN} provider="fake" refresh={0} sources={SOURCES} />);
    const api = await fileItem("src/api.ts");
    const toggle = screen.getByRole("button", { name: "Подсветка" });
    expect(toggle).toHaveAttribute("aria-pressed", "true");

    await user.click(toggle);

    expect(toggle).toHaveAttribute("aria-pressed", "false");
    expect(within(api).queryByLabelText(/Источник/)).not.toBeInTheDocument();
    expect(api).not.toHaveClass("tree-file--cited");
    expect(folderItem("src")).not.toHaveClass("tree-folder--cited");
    unmount();

    render(<ProjectFiles root={SHOWN} provider="fake" refresh={0} sources={SOURCES} />);
    await fileItem("src/api.ts");
    expect(screen.getByRole("button", { name: "Подсветка" })).toHaveAttribute("aria-pressed", "false");
  });

  it("hides a layer with its checkbox and counts the layers shown", async () => {
    mockFiles(() => listed);
    const user = userEvent.setup();
    render(<ProjectFiles root={SHOWN} provider="fake" refresh={0} />);
    await fileItem("src/api.ts");

    const layersButton = screen.getByRole("button", { name: "Слои" });
    expect(layersButton).toHaveTextContent("3/3");
    expect(layersButton).toHaveAttribute("aria-haspopup");
    await user.click(layersButton);
    const layers = screen.getByRole("group", { name: "Слои" });
    expect(within(layers).getByRole("checkbox", { name: "Документация заказчика" })).toBeChecked();
    expect(within(layers).getByRole("checkbox", { name: "Техническая документация" })).toBeChecked();
    await user.click(within(layers).getByRole("checkbox", { name: "Код" }));

    expect(layersButton).toHaveTextContent("2/3");
    expect(screen.queryByRole("treeitem", { name: "src/api.ts" })).not.toBeInTheDocument();
    expect(screen.queryByText("src")).not.toBeInTheDocument();
    expect(screen.getByRole("treeitem", { name: "docs/client/project.md" })).toBeInTheDocument();
    expect(within(layers).getByRole("checkbox", { name: "Код" })).not.toBeChecked();

    await user.keyboard("{Escape}");
    expect(screen.queryByRole("group", { name: "Слои" })).not.toBeInTheDocument();
  });

  it("marks the last child of each level, where the guide line turns into a corner", async () => {
    mockFiles(() => listed);
    render(<ProjectFiles root={SHOWN} provider="fake" refresh={0} />);

    expect(await fileItem("src/App.tsx")).toHaveClass("tree-node--last");
    expect(await fileItem("src/api.ts")).not.toHaveClass("tree-node--last");
    expect(await fileItem("CONTEXT.md")).toHaveClass("tree-node--last");
    expect(folderItem("src")).not.toHaveClass("tree-node--last");
    expect(await fileItem("docs/architecture.md")).toHaveClass("tree-node--last");
  });

  it("marks the guide lines that lead to the answer's files, and drops them with the highlight", async () => {
    mockFiles(() => listed);
    const user = userEvent.setup();
    render(<ProjectFiles root={SHOWN} provider="fake" refresh={0} sources={SOURCES} />);
    const api = await fileItem("src/api.ts");

    expect(api).toHaveClass("tree-node--hot");
    expect(folderItem("src")).toHaveClass("tree-node--hot");
    expect(folderItem("docs")).toHaveClass("tree-node--hot-after");
    expect(folderItem("adr")).not.toHaveClass("tree-node--hot");

    await user.click(screen.getByRole("button", { name: "Подсветка" }));
    expect(api).not.toHaveClass("tree-node--hot");
  });

  it("searches by path, keeping the folders on the way to a match", async () => {
    mockFiles(() => listed);
    const user = userEvent.setup();
    render(<ProjectFiles root={SHOWN} provider="fake" refresh={0} />);
    await fileItem("src/api.ts");

    await user.type(screen.getByRole("searchbox", { name: "Поиск по пути" }), "adr/0001");

    expect(treeItems()).toEqual(["docs/adr/0001-rust-core.md"]);
    expect(screen.getByText("adr")).toBeInTheDocument();
    expect(screen.getByText("docs")).toBeInTheDocument();
    expect(screen.queryByText("src")).not.toBeInTheDocument();

    await user.clear(screen.getByRole("searchbox", { name: "Поиск по пути" }));
    await user.type(screen.getByRole("searchbox", { name: "Поиск по пути" }), "нет такого");
    expect(treeItems()).toEqual([]);
    expect(screen.getByText("Ничего не найдено")).toBeInTheDocument();
  });

  it("reads the changed files again with the tree", async () => {
    let changed: string[] = [];
    const calls = mockFiles(() => listed, undefined, () => changed);
    const { rerender } = render(<ProjectFiles root={SHOWN} provider="fake" refresh={0} />);
    expect(await screen.findByRole("radio", { name: "Изменены 0" })).toBeInTheDocument();

    changed = ["src/api.ts"];
    rerender(<ProjectFiles root={SHOWN} provider="fake" refresh={1} />);

    expect(await screen.findByRole("radio", { name: "Изменены 1" })).toBeInTheDocument();
    expect(calls.changedCalls).toHaveLength(2);
  });

  it("still shows the tree when the changed files cannot be read", async () => {
    mockFiles(() => listed, undefined, () => {
      throw { kind: "internal", message: "git не отвечает" };
    });
    render(<ProjectFiles root={SHOWN} provider="fake" refresh={0} />);

    expect(await fileItem("src/api.ts")).toBeInTheDocument();
    expect(screen.getByRole("radio", { name: "Изменены 0" })).toBeInTheDocument();
  });

  it("opens the folders to a file, scrolls to it and focuses it when asked to show it", async () => {
    mockFiles(() => listed);
    const user = userEvent.setup();
    const { rerender } = render(<ProjectFiles root={SHOWN} provider="fake" refresh={0} />);
    await fileItem("src/api.ts");
    await user.click(screen.getByText("src"));
    const folder = screen.getByText("src").closest("details") as HTMLDetailsElement;
    expect(folder.open).toBe(false);

    rerender(<ProjectFiles root={SHOWN} provider="fake" refresh={0} focusPath={{ path: "src/api.ts", id: 1 }} />);

    await waitFor(() => expect(within(screen.getByRole("treeitem", { name: "src/api.ts" })).getByRole("button")).toHaveFocus());
    expect(folder.open).toBe(true);
  });

  it("shows a file outside the packages under «Вне знаний» and focuses it when asked to show it", async () => {
    const summaryFile = "docs/summaries/2026-12-09-1041.md";
    mockFiles(() => listed);
    const { rerender } = render(<ProjectFiles root={SHOWN} provider="fake" refresh={0} />);
    await fileItem("src/api.ts");
    expect(screen.queryByRole("group", { name: "Вне знаний" })).not.toBeInTheDocument();

    rerender(<ProjectFiles root={SHOWN} provider="fake" refresh={0} focusPath={{ path: summaryFile, id: 1, outside: true }} />);

    const outside = await screen.findByRole("group", { name: "Вне знаний" });
    const item = within(outside).getByRole("treeitem", { name: summaryFile });
    await waitFor(() => expect(item).toHaveFocus());
    expect(item).toHaveTextContent("2026-12-09-1041.md");

    rerender(<ProjectFiles root={SHOWN} provider="fake" refresh={0} focusPath={{ path: "src/api.ts", id: 2 }} />);

    await waitFor(() => expect(within(screen.getByRole("treeitem", { name: "src/api.ts" })).getByRole("button")).toHaveFocus());
    expect(screen.queryByRole("group", { name: "Вне знаний" })).not.toBeInTheDocument();
  });

  it("does not claim a file missing from the tree is outside the knowledge unless told so", async () => {
    mockFiles(() => listed);
    const { rerender } = render(<ProjectFiles root={SHOWN} provider="fake" refresh={0} />);
    await fileItem("src/api.ts");

    rerender(<ProjectFiles root={SHOWN} provider="fake" refresh={0} focusPath={{ path: "src/renamed.ts", id: 1 }} />);
    await act(async () => {});

    expect(screen.queryByRole("group", { name: "Вне знаний" })).not.toBeInTheDocument();
  });

  it("shows a file the filters hide when asked to show it", async () => {
    mockFiles(() => listed);
    const user = userEvent.setup();
    const { rerender } = render(<ProjectFiles root={SHOWN} provider="fake" refresh={0} />);
    await fileItem("src/api.ts");
    await user.type(screen.getByRole("searchbox", { name: "Поиск по пути" }), "adr");
    expect(screen.queryByRole("treeitem", { name: "src/api.ts" })).not.toBeInTheDocument();

    rerender(<ProjectFiles root={SHOWN} provider="fake" refresh={0} focusPath={{ path: "src/api.ts", id: 1 }} />);

    await waitFor(() => expect(within(screen.getByRole("treeitem", { name: "src/api.ts" })).getByRole("button")).toHaveFocus());
    expect(screen.getByRole("searchbox", { name: "Поиск по пути" })).toHaveValue("");
  });
});
