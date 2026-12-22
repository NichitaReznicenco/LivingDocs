import { useEffect, useMemo, useRef, useState } from "react";

import {
  AnswerSource,
  PackageFiles,
  PackageKind,
  Provider,
  changedFiles,
  errorMessage,
  openFile,
  projectFiles,
  projectLayers,
} from "./api";
import { DocumentModal, Opened } from "./DocumentModal";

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

/** `unmarked`: a file waiting for Claude Code to give it a layer, which goes to no package until then. */
type FileState = PackageFiles["state"] | "unmarked";
type LeafKind = PackageKind | "unmarked";

/** The short label a row carries only while its file is not in the notebook; a file that is in it shows nothing. */
function stateMark(state: FileState): string | null {
  switch (state) {
    case "in_notebook":
      return null;
    case "unmarked":
      return "не размечен";
    case "changed":
      return "изменён";
    case "not_in_notebook":
      return "не в блокноте";
    case "skipped":
      return "пропущен";
    case "failed":
      return "ошибка";
  }
}

const STATE_HINT: Record<FileState, string> = {
  in_notebook: "в блокноте",
  changed: "изменён — синхронизируйте",
  not_in_notebook: "не в блокноте",
  skipped: "пропущен",
  failed: "ошибка",
  unmarked: "не в блокноте, пока Claude Code не определит слой",
};

const layerName = (kind: LeafKind) =>
  kind === "unmarked" ? "Слой не определён" : (LAYERS.find((layer) => layer.kind === kind)?.name ?? kind);

/**
 * Whether the catalog can open the file: not one of a package that did not reach the notebook, nor one waiting for a
 * layer unless it is Markdown, which the catalog opens as technical documentation meanwhile.
 */
function opens(file: FileLeaf): boolean {
  if (file.state === "unmarked") return file.path.endsWith(".md");
  return file.state !== "skipped" && file.state !== "failed";
}

/** `alone` marks a file left out of a package that went to the notebook without it. */
type FileLeaf = { path: string; name: string; packageName: string; kind: LeafKind; state: FileState; alone: boolean };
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
 * those a built package went without, both marked «пропущен»; then the files waiting for a layer. A file in two
 * packages is listed once.
 */
function listLeaves(packages: PackageFiles[], waiting: string[]): FileLeaf[] {
  const leaves = new Map<string, FileLeaf>();
  const add = (path: string, leaf: Omit<FileLeaf, "path" | "name">) => {
    if (!leaves.has(path)) leaves.set(path, { path, name: path.slice(path.lastIndexOf("/") + 1), ...leaf });
  };
  for (const item of packages) {
    const leaf = { packageName: item.name, kind: item.kind };
    for (const path of item.files) add(path, { ...leaf, state: item.state, alone: false });
    for (const path of item.left_out ?? []) add(path, { ...leaf, state: "skipped", alone: true });
  }
  for (const path of waiting) add(path, { packageName: "", kind: "unmarked", state: "unmarked", alone: false });
  return [...leaves.values()];
}

/** The repository's folder tree of the given files. */
function buildTree(leaves: FileLeaf[]): Folder {
  const root = newFolder("");
  for (const leaf of leaves) addLeaf(root, leaf);
  return root;
}

function closedTitle(file: FileLeaf): string {
  if (file.state === "unmarked") return `${file.path} — ${STATE_HINT.unmarked}`;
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
  const rows = [
    ...folders.map((child) => ({ folder: child, hot: numbers !== null && holdsCited(child, numbers) })),
    ...files.map((file) => ({ file, hot: numbers?.has(file.path) ?? false })),
  ];
  const after = rows.map(() => "");
  // A row's lower guide stays lit while a later sibling is lit, so the flag is read from the end.
  let later = false;
  for (let index = rows.length - 1; index >= 0; index--) {
    after[index] = later ? " tree-node--hot-after" : "";
    later = later || rows[index].hot;
  }
  return (
    <ul role="group" className="tree-level">
      {rows.map((row, index) => {
        const node = `tree-node${row.hot ? " tree-node--hot" : ""}${after[index]}${index === rows.length - 1 ? " tree-node--last" : ""}`;
        if ("folder" in row) {
          const child = row.folder;
          return (
            <li key={`d:${child.name}`} className={`${node} tree-folder${row.hot ? " tree-folder--cited" : ""}`}>
              <details open>
                <FolderSummary name={child.name} cited={row.hot} />
                <FolderView folder={child} numbers={numbers} onOpen={onOpen} />
              </details>
            </li>
          );
        }
        const file = row.file;
        const number = numbers?.get(file.path);
        const mark = stateMark(file.state);
        const layer = layerName(file.kind);
        return (
          <li
            key={`f:${file.path}`}
            role="treeitem"
            aria-label={file.path}
            data-path={file.path}
            tabIndex={-1}
            title={layer}
            className={`${node} tree-file tree-file--${file.state}${number === undefined ? "" : " tree-file--cited"}`}
          >
            <span aria-hidden="true" className={`tree-dot tree-dot--${file.kind}`} />
            {!opens(file) ? (
              <span className="tree-open" title={closedTitle(file)}>
                <span className="tree-name">{file.name}</span>
              </span>
            ) : (
              <button
                type="button"
                className="tree-open"
                title={
                  file.state === "unmarked"
                    ? `${file.path} — ${STATE_HINT.unmarked}`
                    : `${file.path} — ${layer.toLowerCase()}, пакет «${file.packageName}», ${STATE_HINT[file.state]}`
                }
                onClick={() => onOpen(file.path)}
              >
                <span className="tree-name">{file.name}</span>
              </button>
            )}
            {mark && (
              <span className="tree-state" title={STATE_HINT[file.state]}>
                {mark}
              </span>
            )}
            {number !== undefined && (
              <span className="source-badge" aria-label={`Источник ${number}`} title={`Источник ${number} ответа`}>
                {number}
              </span>
            )}
          </li>
        );
      })}
    </ul>
  );
}

/** The row of a folder: chevron, folder icon, name, and a dot when the answer's files lie inside. */
function FolderSummary({ name, cited }: { name: string; cited: boolean }) {
  return (
    <summary>
      <svg aria-hidden="true" className="tree-chevron" width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.4" strokeLinecap="round" strokeLinejoin="round">
        <path d="m9 6 6 6-6 6" />
      </svg>
      <svg aria-hidden="true" className="tree-folder-icon" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinejoin="round">
        <path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z" />
      </svg>
      <span className="tree-name">{name}</span>
      {cited && <span className="tree-folder-mark" title="Внутри есть источники ответа" />}
    </summary>
  );
}

type Answer =
  | { state: "listed"; packages: PackageFiles[]; changed: string[]; waiting: string[] }
  | { state: "failed"; message: string };

/** An answer with the folder and provider it was asked for; shown only while both are still current. */
type Listing = { root: string; provider: Provider | null; answer: Answer };

/**
 * A request to show a file; `id` tells a repeated request for the same path from the one already shown. `outside`: the
 * file is known to be in no package, such as a summary, so it is shown apart when the tree does not hold it.
 */
export type FocusRequest = { path: string; id: number; outside?: boolean };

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
        aria-label="Слои"
        title={`Слои: показано ${LAYERS.length - hidden.size} из ${LAYERS.length}`}
        aria-haspopup="true"
        aria-expanded={open}
        onClick={() => setOpen((current) => !current)}
      >
        <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round">
          <path d="m12 3 9 5-9 5-9-5z" />
          <path d="m3 13 9 5 9-5" />
        </svg>
        <span className="files-tool-count">
          {LAYERS.length - hidden.size}/{LAYERS.length}
        </span>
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
 * the way (the highlight can be switched off). A `focusPath` request opens the folders to the file and focuses it; a
 * file the request marks `outside` is shown and focused under «Вне знаний» below the tree. A click on a file of
 * the tree opens it in the document dialog.
 */
export function ProjectFiles({
  root,
  provider,
  refresh,
  sources = null,
  focusPath = null,
}: {
  root: string;
  provider: Provider | null;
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
  const outsideTree = useRef<HTMLDivElement>(null);
  /** The file asked for that is in no package: the notebook never gets it, so it stands apart from the tree. */
  const [outside, setOutside] = useState<string | null>(null);

  useEffect(() => setOutside(null), [requestedRoot, provider]);

  useEffect(() => {
    if (requestedRoot === "") return;
    let cancelled = false;
    const keep = (answer: Answer) => {
      if (!cancelled) setListing({ root: requestedRoot, provider, answer });
    };
    const timer = setTimeout(() => {
      Promise.all([
        projectFiles(requestedRoot),
        changedFiles(requestedRoot).catch((): string[] => []),
        projectLayers(requestedRoot)
          .then((marks) => marks.filter((mark) => mark.layer === null).map((mark) => mark.path))
          .catch((): string[] => []),
      ])
        .then(([packages, changed, waiting]) => keep({ state: "listed", packages, changed, waiting }))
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
      if (id === lastOpen.current) setOpened({ state: "shown", view, cited: null, root: requestedRoot });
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
  const leaves = useMemo(() => (listed ? listLeaves(listed.packages, listed.waiting) : []), [listed]);
  const changed = useMemo(() => new Set(listed?.changed ?? []), [listed]);
  const numbers = useMemo(
    () => new Map((sources ?? []).flatMap((source) => (source.path === null ? [] : [[source.path, source.number] as const]))),
    [sources],
  );

  const search = query.trim().toLowerCase();
  const passes = (leaf: FileLeaf) =>
    (leaf.kind === "unmarked" || !hiddenLayers.has(leaf.kind)) &&
    (search === "" || leaf.path.toLowerCase().includes(search)) &&
    (filter === "all" || (filter === "answer" ? numbers.has(leaf.path) : changed.has(leaf.path)));
  const visible = leaves.filter(passes);
  const counts: Record<Filter, number> = {
    all: leaves.length,
    answer: leaves.filter((leaf) => numbers.has(leaf.path)).length,
    changed: leaves.filter((leaf) => changed.has(leaf.path)).length,
  };

  useEffect(() => {
    if (focusPath === null || shownFocus.current === focusPath || listed === null) return;
    const leaf = leaves.find((candidate) => candidate.path === focusPath.path);
    if (leaf === undefined) {
      if (focusPath.outside !== true) return;
      if (outside !== focusPath.path) {
        setOutside(focusPath.path);
        return;
      }
    } else if (outside !== null) {
      setOutside(null);
      return;
    } else if (!passes(leaf)) {
      setQuery("");
      setFilter("all");
      setHiddenLayers(new Set());
      return;
    }
    const item = [tree.current, outsideTree.current]
      .flatMap((holder) => [...(holder?.querySelectorAll<HTMLElement>("[data-path]") ?? [])])
      .find((candidate) => candidate.dataset.path === focusPath.path);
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
  const empty: { title: string; sub: string } | null =
    leaves.length === 0
      ? null
      : filter === "answer" && counts.answer === 0
        ? { title: "Источников нет", sub: "В последнем ответе нет сносок на файлы" }
        : filter === "changed" && counts.changed === 0
          ? { title: "Изменений нет", sub: "Всё закоммичено" }
          : visible.length === 0
            ? { title: "Ничего не найдено", sub: "Измените запрос или слои" }
            : null;

  return (
    <section aria-label="Файлы проекта" className="files">
      <h2 className="visually-hidden">Файлы проекта</h2>
      {requestedRoot === "" && <p className="files-note">Укажите папку проекта</p>}
      {answer?.state === "failed" && <p className="files-note">{answer.message}</p>}
      {listed && (
        <div className="files-tools">
          <div className="files-bar">
            <div className="files-find">
              <svg aria-hidden="true" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round">
                <circle cx="11" cy="11" r="7" />
                <path d="m20 20-3.5-3.5" />
              </svg>
              <input
                type="search"
                className="files-search"
                aria-label="Поиск по пути"
                placeholder="Поиск"
                value={query}
                onChange={(event) => setQuery(event.currentTarget.value)}
              />
            </div>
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
              aria-label="Подсветка"
              aria-pressed={highlight}
              title="Подсветить файлы выбранного ответа в дереве"
              onClick={() => setHighlight(!highlight)}
            >
              <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round">
                <path d="m9 11-6 6v3h9l3-3" />
                <path d="m22 12-4.6 4.6a2 2 0 0 1-2.8 0l-5.2-5.2a2 2 0 0 1 0-2.8L14 4" />
              </svg>
            </button>
          </div>
          <div role="radiogroup" aria-label="Показать файлы" className="segmented segmented--three files-segments">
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
        </div>
      )}
      {listed && empty === null && (
        <div role="tree" aria-label="Дерево файлов" className="tree" ref={tree}>
          <details open className="tree-root">
            <FolderSummary name={folderName} cited={false} />
            <FolderView folder={buildTree(visible)} numbers={highlight ? numbers : null} onOpen={open} />
          </details>
        </div>
      )}
      {listed && outside !== null && (
        <div role="tree" aria-label="Файлы вне знаний" className="tree tree-outside" ref={outsideTree}>
          <p aria-hidden="true" className="tree-outside-title">
            Вне знаний
          </p>
          <ul role="group" aria-label="Вне знаний" className="tree-level">
            <li
              role="treeitem"
              aria-label={outside}
              data-path={outside}
              tabIndex={-1}
              title={`${outside} — не отправляется в блокнот`}
              className="tree-node tree-node--last tree-file tree-file--outside"
            >
              <span className="tree-open">
                <span className="tree-name">{outside.split("/").pop()}</span>
              </span>
            </li>
          </ul>
        </div>
      )}
      {empty && (
        <div className="files-empty">
          <svg aria-hidden="true" width="28" height="28" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round">
            <circle cx="12" cy="12" r="3.5" />
            <path d="M3 12h5.5M15.5 12H21" />
          </svg>
          <p className="files-empty-title">{empty.title}</p>
          <p className="files-empty-sub">{empty.sub}</p>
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
