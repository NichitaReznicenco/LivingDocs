import { useEffect, useMemo, useRef, useState } from "react";

import {
  AnswerSource,
  PackageFiles,
  PackageKind,
  Settings,
  changedFiles,
  errorMessage,
  openFile,
  projectFiles,
} from "./api";
import { DocumentModal, Opened } from "./DocumentModal";
import { KIND_MARKS } from "./kinds";

/** Typing a path fires a change per keystroke; each lookup reads every document of the project. */
const TYPING_PAUSE_MS = 250;
const HIGHLIGHT_KEY = "livingdocs.tree-highlight";

/** The three layers a package kind belongs to, as the layers button names them. */
const LAYERS: readonly { kind: PackageKind; name: string }[] = [
  { kind: "client", name: "Документация заказчика" },
  { kind: "docs", name: "Техническая документация" },
  { kind: "code", name: "Код" },
];

type Filter = "all" | "answer" | "changed";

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

function addLeaf(root: Folder, leaf: FileLeaf) {
  const parts = leaf.path.split("/");
  let folder = root;
  for (const part of parts.slice(0, -1)) {
    let next = folder.folders.get(part);
    if (!next) {
      next = newFolder(part);
      folder.folders.set(part, next);
    }
    folder = next;
  }
  folder.files.push(leaf);
}

/**
 * The files each package is made of, left-out ones included: those of a package that did not reach the notebook, and
 * those a built package went without, both marked «пропущен». A file in two packages is listed once.
 */
function listLeaves(packages: PackageFiles[]): FileLeaf[] {
  const leaves = new Map<string, FileLeaf>();
  const add = (path: string, leaf: Omit<FileLeaf, "path" | "name">) => {
    if (!leaves.has(path)) leaves.set(path, { path, name: path.slice(path.lastIndexOf("/") + 1), ...leaf });
  };
  for (const item of packages) {
    const leaf = { packageName: item.name, kind: item.kind };
    for (const path of item.files) add(path, { ...leaf, state: item.state, alone: false });
    for (const path of item.left_out ?? []) add(path, { ...leaf, state: "skipped", alone: true });
  }
  return [...leaves.values()];
}

/** The repository's folder tree of the given files. */
function buildTree(leaves: FileLeaf[]): Folder {
  const root = newFolder("");
  for (const leaf of leaves) addLeaf(root, leaf);
  return root;
}

function leftOutTitle(file: FileLeaf): string {
  return file.alone
    ? `${file.path} — файл не вошёл в пакет «${file.packageName}»`
    : `${file.path} — пакет «${file.packageName}» не попал в блокнот`;
}

/** Whether a file of the folder, however deep, is one of the answer's sources. */
function holdsCited(folder: Folder, numbers: Map<string, number>): boolean {
  return folder.files.some((file) => numbers.has(file.path)) || [...folder.folders.values()].some((child) => holdsCited(child, numbers));
}

/**
 * One level of the tree. `numbers` is the source number of each file the highlighted answer stands on, null while the
 * highlight is off.
 */
function FolderView({
  folder,
  numbers,
  onOpen,
}: {
  folder: Folder;
  numbers: Map<string, number> | null;
  onOpen: (path: string) => void;
}) {
  const folders = [...folder.folders.values()].sort((a, b) => a.name.localeCompare(b.name));
  const files = [...folder.files].sort((a, b) => a.name.localeCompare(b.name));
  return (
    <ul role="group" className="tree-level">
      {folders.map((child) => (
        <li key={child.name} className={`tree-folder${numbers && holdsCited(child, numbers) ? " tree-folder--cited" : ""}`}>
          <details open>
            <summary>{child.name}</summary>
            <FolderView folder={child} numbers={numbers} onOpen={onOpen} />
          </details>
        </li>
      ))}
      {files.map((file) => {
        const number = numbers?.get(file.path);
        return (
          <li
            key={file.path}
            role="treeitem"
            aria-label={file.path}
            data-path={file.path}
            tabIndex={-1}
            className={`tree-file tree-file--${file.state}${number === undefined ? "" : " tree-file--cited"}`}
          >
            {leftOut(file.state) ? (
              <span className="tree-open" title={leftOutTitle(file)}>
                <span className="tree-name">{file.name}</span>
              </span>
            ) : (
              <button type="button" className="tree-open" title={`${file.path} — пакет «${file.packageName}»`} onClick={() => onOpen(file.path)}>
                <span className="tree-name">{file.name}</span>
              </button>
            )}
            {number !== undefined && (
              <span className="source-badge" aria-label={`Источник ${number}`} title={`Источник ${number} ответа`}>
                {number}
              </span>
            )}
            <span className={`kind-badge kind-badge--${file.kind}`}>{KIND_MARKS[file.kind]}</span>
            <span className="tree-state">{stateText(file.state)}</span>
          </li>
        );
      })}
    </ul>
  );
}

type Answer = { state: "listed"; packages: PackageFiles[]; changed: string[] } | { state: "failed"; message: string };

/** An answer with the folder and provider it was asked for; shown only while both are still current. */
type Listing = { root: string; provider: Settings["provider"] | null; answer: Answer };

/** A request to show a file; `id` tells a repeated request for the same path from the one already shown. */
export type FocusRequest = { path: string; id: number };

/** The highlight's state, kept in `localStorage`: it is the window's state, not the project's data. */
function useStoredHighlight(): [boolean, (on: boolean) => void] {
  const [on, setOn] = useState(() => {
    try {
      return localStorage.getItem(HIGHLIGHT_KEY) !== "0";
    } catch {
      return true;
    }
  });
  function change(next: boolean) {
    setOn(next);
    try {
      localStorage.setItem(HIGHLIGHT_KEY, next ? "1" : "0");
    } catch {
      // A window without storage keeps the state for this run only.
    }
  }
  return [on, change];
}

/** The dropdown of the layers with a colored checkbox each; Escape and a click outside close it. */
function LayersMenu({ hidden, onToggle }: { hidden: Set<PackageKind>; onToggle: (kind: PackageKind) => void }) {
  const [open, setOpen] = useState(false);
  const holder = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const onKey = (event: KeyboardEvent) => event.key === "Escape" && setOpen(false);
    const onPointer = (event: MouseEvent) => {
      if (holder.current && !holder.current.contains(event.target as Node)) setOpen(false);
    };
    document.addEventListener("keydown", onKey);
    document.addEventListener("mousedown", onPointer);
    return () => {
      document.removeEventListener("keydown", onKey);
      document.removeEventListener("mousedown", onPointer);
    };
  }, [open]);

  return (
    <div className="layers" ref={holder}>
      <button
        type="button"
        className="files-tool"
        aria-haspopup="true"
        aria-expanded={open}
        onClick={() => setOpen((current) => !current)}
      >
        Слои {LAYERS.length - hidden.size}/{LAYERS.length}
      </button>
      {open && (
        <div role="group" aria-label="Слои" className="layers-menu">
          {LAYERS.map(({ kind, name }) => (
            <label key={kind} className={`layers-item layers-item--${kind}`}>
              <input type="checkbox" checked={!hidden.has(kind)} onChange={() => onToggle(kind)} />
              <span aria-hidden="true" className={`layer-dot layer-dot--${kind}`} />
              {name}
            </label>
          ))}
        </div>
      )}
    </div>
  );
}

/**
 * The project's files as the notebook gets them, laid out as the repository's folders: documentation and code
 * together, with guide lines for the levels. Asked again whenever the folder, the provider or `refresh` (bumped after
 * every sync) changes, together with the files git sees changed. A path search, the layers and «Все / В ответе /
 * Изменены» narrow the tree; `sources`, the selected answer's, number its files with a badge and light the folders on
 * the way (the highlight can be switched off). A `focusPath` request opens the folders to the file and focuses it. A
 * click on a file opens it in the document dialog.
 */
export function ProjectFiles({
  root,
  provider,
  refresh,
  sources = null,
  focusPath = null,
}: {
  root: string;
  provider: Settings["provider"] | null;
  refresh: number;
  sources?: AnswerSource[] | null;
  focusPath?: FocusRequest | null;
}) {
  const requestedRoot = root.trim();
  const [listing, setListing] = useState<Listing | null>(null);
  const [opened, setOpened] = useState<Opened | null>(null);
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<Filter>("all");
  const [hiddenLayers, setHiddenLayers] = useState<Set<PackageKind>>(new Set());
  const [highlight, setHighlight] = useStoredHighlight();
  const lastOpen = useRef(0);
  const tree = useRef<HTMLDivElement>(null);
  const shownFocus = useRef<FocusRequest | null>(null);

  useEffect(() => {
    if (requestedRoot === "") return;
    let cancelled = false;
    const keep = (answer: Answer) => {
      if (!cancelled) setListing({ root: requestedRoot, provider, answer });
    };
    const timer = setTimeout(() => {
      Promise.all([projectFiles(requestedRoot), changedFiles(requestedRoot).catch((): string[] => [])])
        .then(([packages, changed]) => keep({ state: "listed", packages, changed }))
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
  const listed = answer?.state === "listed" ? answer : null;
  const leaves = useMemo(() => (listed ? listLeaves(listed.packages) : []), [listed]);
  const changed = useMemo(() => new Set(listed?.changed ?? []), [listed]);
  const numbers = useMemo(
    () => new Map((sources ?? []).flatMap((source) => (source.path === null ? [] : [[source.path, source.number] as const]))),
    [sources],
  );

  const search = query.trim().toLowerCase();
  const passes = (leaf: FileLeaf) =>
    !hiddenLayers.has(leaf.kind) &&
    (search === "" || leaf.path.toLowerCase().includes(search)) &&
    (filter === "all" || (filter === "answer" ? numbers.has(leaf.path) : changed.has(leaf.path)));
  const visible = leaves.filter(passes);
  const counts: Record<Filter, number> = {
    all: leaves.length,
    answer: leaves.filter((leaf) => numbers.has(leaf.path)).length,
    changed: leaves.filter((leaf) => changed.has(leaf.path)).length,
  };

  useEffect(() => {
    if (focusPath === null || shownFocus.current === focusPath) return;
    const leaf = leaves.find((candidate) => candidate.path === focusPath.path);
    if (leaf === undefined) return;
    if (!passes(leaf)) {
      setQuery("");
      setFilter("all");
      setHiddenLayers(new Set());
      return;
    }
    const item = [...(tree.current?.querySelectorAll<HTMLElement>("[data-path]") ?? [])].find(
      (candidate) => candidate.dataset.path === focusPath.path,
    );
    if (item === undefined) return;
    shownFocus.current = focusPath;
    for (let parent = item.parentElement; parent; parent = parent.parentElement) {
      if (parent instanceof HTMLDetailsElement) parent.open = true;
    }
    item.scrollIntoView?.({ block: "nearest" });
    (item.querySelector("button") ?? item).focus();
  });

  const left =
    answer?.state === "listed"
      ? answer.packages.flatMap((item) =>
          item.state === "skipped" ? [`${item.name} — пропущен: ${item.reason}`] : item.state === "failed" ? [`${item.name} — ошибка: ${item.reason}`] : [],
        )
      : [];
  const folderName = requestedRoot.split(/[\\/]/).filter(Boolean).pop() ?? requestedRoot;
  const emptyNote =
    leaves.length === 0
      ? null
      : filter === "answer" && counts.answer === 0
        ? "В последнем ответе нет источников"
        : filter === "changed" && counts.changed === 0
          ? "Нет изменений без коммита"
          : visible.length === 0
            ? "Ничего не найдено"
            : null;

  return (
    <section aria-label="Файлы проекта" className="files">
      <h2>Файлы проекта</h2>
      {requestedRoot === "" && <p className="files-note">Укажите папку проекта</p>}
      {answer?.state === "failed" && <p className="files-note">{answer.message}</p>}
      {listed && (
        <div className="files-tools">
          <input
            type="search"
            className="files-search"
            aria-label="Поиск по файлам"
            placeholder="Поиск по пути"
            value={query}
            onChange={(event) => setQuery(event.currentTarget.value)}
          />
          <div role="radiogroup" aria-label="Показать файлы" className="segmented segmented--three">
            {(
              [
                ["all", "Все"],
                ["answer", "В ответе"],
                ["changed", "Изменены"],
              ] as const
            ).map(([value, label]) => (
              <button
                key={value}
                type="button"
                role="radio"
                aria-checked={filter === value}
                className="segmented-item"
                onClick={() => setFilter(value)}
              >
                {label} <span className="segmented-count">{counts[value]}</span>
              </button>
            ))}
          </div>
          <div className="files-options">
            <LayersMenu
              hidden={hiddenLayers}
              onToggle={(kind) =>
                setHiddenLayers((current) => {
                  const next = new Set(current);
                  if (!next.delete(kind)) next.add(kind);
                  return next;
                })
              }
            />
            <button
              type="button"
              className="files-tool"
              aria-pressed={highlight}
              title="Подсветить файлы выбранного ответа"
              onClick={() => setHighlight(!highlight)}
            >
              Подсветка
            </button>
          </div>
        </div>
      )}
      {listed && (
        <div role="tree" aria-label="Дерево файлов" className="tree" ref={tree}>
          <details open className="tree-root">
            <summary>{folderName}</summary>
            <FolderView folder={buildTree(visible)} numbers={highlight ? numbers : null} onOpen={open} />
          </details>
        </div>
      )}
      {emptyNote && <p className="files-note">{emptyNote}</p>}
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
