import { useEffect, useRef, useState } from "react";

import { PackageFiles, PackageKind, Settings, errorMessage, openFile, projectFiles } from "./api";
import { DocumentModal, Opened } from "./DocumentModal";
import { KIND_MARKS } from "./kinds";

/** Typing a path fires a change per keystroke; each lookup reads every document of the project. */
const TYPING_PAUSE_MS = 250;


type FileState = PackageFiles["state"];

function stateText(state: FileState): string {
  switch (state) {
    case "in_notebook":
      return "в блокноте";
    case "changed":
      return "изменён — синхронизируйте";
    case "not_in_notebook":
      return "не в блокноте";
    case "skipped":
      return "пропущен";
    case "failed":
      return "ошибка";
  }
}

/** A package that did not reach the notebook: its files are listed but cannot be opened from the catalog. */
const leftOut = (state: FileState) => state === "skipped" || state === "failed";

/** `alone` marks a file left out of a package that went to the notebook without it. */
type FileLeaf = { path: string; name: string; packageName: string; kind: PackageKind; state: FileState; alone: boolean };
type Folder = { name: string; folders: Map<string, Folder>; files: FileLeaf[] };

const newFolder = (name: string): Folder => ({ name, folders: new Map(), files: [] });

function addLeaf(root: Folder, path: string, leaf: Omit<FileLeaf, "path" | "name">) {
  const parts = path.split("/");
  let folder = root;
  for (const part of parts.slice(0, -1)) {
    let next = folder.folders.get(part);
    if (!next) {
      next = newFolder(part);
      folder.folders.set(part, next);
    }
    folder = next;
  }
  if (!folder.files.some((file) => file.path === path)) {
    folder.files.push({ path, name: parts[parts.length - 1], ...leaf });
  }
}

/**
 * The repository's folder tree, built from the files each package is made of, left-out ones included: those of a
 * package that did not reach the notebook, and those a built package went without, both marked «пропущен».
 */
function buildTree(packages: PackageFiles[]): Folder {
  const root = newFolder("");
  for (const item of packages) {
    const leaf = { packageName: item.name, kind: item.kind };
    for (const path of item.files) addLeaf(root, path, { ...leaf, state: item.state, alone: false });
    for (const path of item.left_out ?? []) addLeaf(root, path, { ...leaf, state: "skipped", alone: true });
  }
  return root;
}

function leftOutTitle(file: FileLeaf): string {
  return file.alone
    ? `${file.path} — файл не вошёл в пакет «${file.packageName}»`
    : `${file.path} — пакет «${file.packageName}» не попал в блокнот`;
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
          {leftOut(file.state) ? (
            <span className="tree-open" title={leftOutTitle(file)}>
              <span className="tree-name">{file.name}</span>
            </span>
          ) : (
            <button type="button" className="tree-open" title={`${file.path} — пакет «${file.packageName}»`} onClick={() => onOpen(file.path)}>
              <span className="tree-name">{file.name}</span>
            </button>
          )}
          <span className={`kind-badge kind-badge--${file.kind}`}>{KIND_MARKS[file.kind]}</span>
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
 * The project's files as the notebook gets them, laid out as the repository's folders: documentation
 * and code together. Asked again whenever the folder, the provider or `refresh` (bumped after every
 * sync) changes. A click opens the file in the document dialog.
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
  const tree = answer?.state === "listed" ? buildTree(answer.packages) : null;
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
      {tree && (
        <div role="tree" aria-label="Дерево файлов" className="tree">
          <details open className="tree-root">
            <summary>{folderName}</summary>
            <FolderView folder={tree} onOpen={open} />
          </details>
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
