import { useEffect, useRef, useState } from "react";

import { PackageFiles, Settings, errorMessage, openFile, projectFiles } from "./api";
import { DocumentModal, Opened } from "./DocumentModal";

/** Typing a path fires a change per keystroke; each lookup reads every document of the project. */
const TYPING_PAUSE_MS = 250;

/** Packages read from the artifact store outside the repository, not from the project folder. */
const ARTIFACT_PACKAGES = ["История разработки", "Спеки и тикеты"];
const CODE_PACKAGE_PREFIX = "Код: ";
const ARTIFACTS_ROOT = "Артефакты (вне репо)";

type Listed = Extract<PackageFiles, { state: "in_notebook" | "changed" | "not_in_notebook" }>;

function stateText(state: Listed["state"]): string {
  switch (state) {
    case "in_notebook":
      return "в блокноте";
    case "changed":
      return "изменён — синхронизируйте";
    case "not_in_notebook":
      return "не в блокноте";
  }
}

type FileLeaf = { path: string; name: string; packageName: string; kind: "docs" | "code"; state: Listed["state"] };
type Folder = { name: string; folders: Map<string, Folder>; files: FileLeaf[] };

const newFolder = (name: string): Folder => ({ name, folders: new Map(), files: [] });

/** Folder trees of the repository and of the artifact store, built from the files each package is made of. */
function buildTrees(packages: PackageFiles[]): { repo: Folder; artifacts: Folder } {
  const repo = newFolder("");
  const artifacts = newFolder("");
  for (const item of packages) {
    if (item.state === "skipped" || item.state === "failed") continue;
    const inStore = ARTIFACT_PACKAGES.some((prefix) => item.name.startsWith(prefix));
    const kind = item.name.startsWith(CODE_PACKAGE_PREFIX) ? "code" : "docs";
    for (const path of item.files) {
      const parts = path.split("/");
      let folder = inStore ? artifacts : repo;
      for (const part of parts.slice(0, -1)) {
        let next = folder.folders.get(part);
        if (!next) {
          next = newFolder(part);
          folder.folders.set(part, next);
        }
        folder = next;
      }
      if (!folder.files.some((file) => file.path === path)) {
        folder.files.push({ path, name: parts[parts.length - 1], packageName: item.name, kind, state: item.state });
      }
    }
  }
  return { repo, artifacts };
}

function FolderView({ folder, onOpen }: { folder: Folder; onOpen: (path: string) => void }) {
  const folders = [...folder.folders.values()].sort((a, b) => a.name.localeCompare(b.name));
  const files = [...folder.files].sort((a, b) => a.name.localeCompare(b.name));
  return (
    <ul role="group" className="tree-level">
      {folders.map((child) => (
        <li key={child.name} className="tree-folder">
          <details open>
            <summary>{child.name}</summary>
            <FolderView folder={child} onOpen={onOpen} />
          </details>
        </li>
      ))}
      {files.map((file) => (
        <li key={file.path} role="treeitem" aria-label={file.path} className={`tree-file tree-file--${file.state}`}>
          <button type="button" className="tree-open" title={`${file.path} — пакет «${file.packageName}»`} onClick={() => onOpen(file.path)}>
            <span className="tree-name">{file.name}</span>
          </button>
          <span className={`kind-badge kind-badge--${file.kind}`}>{file.kind === "code" ? "код" : "док"}</span>
          <span className="tree-state">{stateText(file.state)}</span>
        </li>
      ))}
    </ul>
  );
}

type Answer = { state: "listed"; packages: PackageFiles[] } | { state: "failed"; message: string };

/** An answer with the folder and provider it was asked for; shown only while both are still current. */
type Listing = { root: string; provider: Settings["provider"] | null; answer: Answer };

/**
 * The project's files as the notebook gets them, laid out as folders: documentation and code of the
 * repository, and the artifact store apart. Asked again whenever the folder, the provider or `refresh`
 * (bumped after every sync) changes. A click opens the file in the document dialog.
 */
export function ProjectFiles({
  root,
  provider,
  refresh,
}: {
  root: string;
  provider: Settings["provider"] | null;
  refresh: number;
}) {
  const requestedRoot = root.trim();
  const [listing, setListing] = useState<Listing | null>(null);
  const [opened, setOpened] = useState<Opened | null>(null);
  const lastOpen = useRef(0);

  useEffect(() => {
    if (requestedRoot === "") return;
    let cancelled = false;
    const keep = (answer: Answer) => {
      if (!cancelled) setListing({ root: requestedRoot, provider, answer });
    };
    const timer = setTimeout(() => {
      projectFiles(requestedRoot)
        .then((packages) => keep({ state: "listed", packages }))
        .catch((failure) => keep({ state: "failed", message: errorMessage(failure) }));
    }, TYPING_PAUSE_MS);
    return () => {
      cancelled = true;
      clearTimeout(timer);
    };
  }, [requestedRoot, provider, refresh]);

  async function open(path: string) {
    const id = ++lastOpen.current;
    setOpened({ state: "loading", title: path, cited: null });
    try {
      const view = await openFile(requestedRoot, path);
      if (id === lastOpen.current) setOpened({ state: "shown", view, cited: null });
    } catch (failure) {
      if (id === lastOpen.current) setOpened({ state: "failed", title: path, message: errorMessage(failure) });
    }
  }

  function close() {
    lastOpen.current++;
    setOpened(null);
  }

  const answer =
    listing !== null && listing.root === requestedRoot && listing.provider === provider ? listing.answer : null;
  const trees = answer?.state === "listed" ? buildTrees(answer.packages) : null;
  const left =
    answer?.state === "listed"
      ? answer.packages.flatMap((item) =>
          item.state === "skipped" ? [`${item.name} — пропущен: ${item.reason}`] : item.state === "failed" ? [`${item.name} — ошибка: ${item.reason}`] : [],
        )
      : [];
  const folderName = requestedRoot.split(/[\\/]/).filter(Boolean).pop() ?? requestedRoot;

  return (
    <section aria-label="Файлы проекта" className="files">
      <h2>Файлы проекта</h2>
      {requestedRoot === "" && <p className="files-note">Укажите папку проекта</p>}
      {answer?.state === "failed" && <p className="files-note">{answer.message}</p>}
      {trees && (
        <div role="tree" aria-label="Дерево файлов" className="tree">
          <details open className="tree-root">
            <summary>{folderName}</summary>
            <FolderView folder={trees.repo} onOpen={open} />
          </details>
          {(trees.artifacts.files.length > 0 || trees.artifacts.folders.size > 0) && (
            <details className="tree-root" open>
              <summary>{ARTIFACTS_ROOT}</summary>
              <div role="group" aria-label={ARTIFACTS_ROOT}>
                <FolderView folder={trees.artifacts} onOpen={open} />
              </div>
            </details>
          )}
        </div>
      )}
      {left.length > 0 && (
        <ul className="files-left">
          {left.map((line) => (
            <li key={line}>{line}</li>
          ))}
        </ul>
      )}
      {opened && <DocumentModal opened={opened} onClose={close} />}
    </section>
  );
}
