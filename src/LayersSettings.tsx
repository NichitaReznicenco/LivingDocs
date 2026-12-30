import { ReactNode, useEffect, useMemo, useRef, useState } from "react";

import { FileLayer, FileMark, KnowledgeStatus, errorMessage, markLayersAgain, projectLayers, setFilesLayer } from "./api";
import { LayerFolder, foldersOf, mainLayer } from "./layerFolders";

const LAYERS: { id: FileLayer; name: string; about: string }[] = [
  { id: "client", name: "Заказчик", about: "Что просили сделать" },
  { id: "docs", name: "Техдок", about: "Что записала команда" },
  { id: "code", name: "Код", about: "Что сделано на самом деле" },
  { id: "none", name: "Вне слоёв", about: "Не участвует в сверке и не уходит в блокнот" },
];

const AUTHORS: Record<NonNullable<FileMark["by"]>, string> = {
  claude_code: "Claude Code",
  person: "вручную",
  folder: "по папке",
};

/** A longer list would make the window slow; the search narrows it. */
const MAX_SHOWN = 200;

const COUNTS = new Intl.PluralRules("ru");
const FILES_WORD: Partial<Record<Intl.LDMLPluralRule, string>> = { one: "файл", few: "файла" };
const filesCounted = (count: number) => `${count} ${FILES_WORD[COUNTS.select(count)] ?? "файлов"}`;

type SetLayer = (paths: string[], layer: FileLayer) => void;

/** Stands for `layer` while not every file has it: a value of its own, so choosing that very layer is a change. */
const MIXED = "mixed";

/**
 * The layer of a file or of a folder's files, the one most of them have. PDFs alone are never code: their text goes to
 * a documentation package.
 */
function LayerSelect({
  of,
  files,
  layer,
  quiet = false,
  onSet,
}: {
  of: string;
  files: FileMark[];
  layer: FileLayer | null;
  quiet?: boolean;
  onSet: SetLayer;
}) {
  const offered = files.every(({ path }) => path.toLowerCase().endsWith(".pdf")) ? LAYERS.filter(({ id }) => id !== "code") : LAYERS;
  const mixed = layer !== null && files.some((file) => file.layer !== layer);
  return (
    <select
      className={`layer-select layer-select--${layer ?? "unmarked"}${quiet ? " layer-select--quiet" : ""}`}
      aria-label={`Слой ${of}`}
      value={mixed ? MIXED : (layer ?? "")}
      onChange={(event) =>
        onSet(
          files.map(({ path }) => path),
          event.currentTarget.value as FileLayer,
        )
      }
    >
      {layer === null && (
        <option value="" disabled>
          Не размечен
        </option>
      )}
      {offered.map(({ id, name }) => (
        <option key={id} value={id}>
          {name}
        </option>
      ))}
      {mixed && (
        <option value={MIXED} disabled hidden>
          {LAYERS.find(({ id }) => id === layer)?.name}
        </option>
      )}
    </select>
  );
}

/**
 * The first `room` of the files, under a heading that told `folder`, each with who set its layer; a layer the same as
 * the `common` one is quiet.
 */
function FileRows({
  files,
  label,
  room = MAX_SHOWN,
  folder = "",
  common = null,
  onSet,
}: {
  files: FileMark[];
  label: string;
  room?: number;
  folder?: string;
  common?: FileLayer | null;
  onSet: SetLayer;
}) {
  return (
    <>
      <ul className="layer-rows" aria-label={label}>
        {files.slice(0, room).map((file) => (
          <li key={file.path} className="layer-row">
            <span className="layer-name" title={file.path}>
              {folder === "" ? file.path : file.path.slice(folder.length + 1)}
            </span>
            {file.by !== null && <span className="layer-author">{AUTHORS[file.by]}</span>}
            <LayerSelect of={file.path} files={[file]} layer={file.layer} quiet={file.layer !== null && file.layer === common} onSet={onSet} />
          </li>
        ))}
      </ul>
      {files.length > room && <p className="settings-sub">Ещё {files.length - room} — уточните поиск</p>}
    </>
  );
}

/**
 * Why files have no layer of Claude Code's and what the person can do about it; nothing when all is marked. Without the
 * notebook no sync runs, and new files are marked only before one, so «Повторить» would do nothing: the notice says
 * the sign-in is needed instead. `children` — the files that wait.
 */
function MarkingNotice({
  knowledge,
  waiting,
  allowed,
  withoutNotebook,
  retrying,
  onRetry,
  onConsents,
  children,
}: {
  knowledge: KnowledgeStatus | null;
  waiting: boolean;
  allowed: boolean;
  withoutNotebook: boolean;
  retrying: boolean;
  onRetry: () => void;
  onConsents: () => void;
  children: ReactNode;
}) {
  if (knowledge?.state === "marking") {
    return (
      <p role="status" className="layers-notice">
        Claude Code размечает слои…
      </p>
    );
  }
  const layers = knowledge?.layers;
  const asksConsent = layers?.state === "needs_consent";
  const failed = layers?.state === "not_marked";
  if (!asksConsent && !failed && !waiting) return null;

  const reason = asksConsent ? "Claude Code ещё не разрешено читать проект" : failed ? layers.reason : null;
  const leadsToConsents = !allowed && (asksConsent || failed);
  const signInFirst = withoutNotebook && !leadsToConsents;
  const remedy = leadsToConsents
    ? "разрешите разметку"
    : signInFirst
      ? "войдите в Gemini Notebook: Claude Code размечает новые файлы перед синхронизацией"
      : "повторите разметку";
  const outcome = waiting
    ? `Новые файлы ждут и не синхронизируются: поставьте им слой вручную или ${remedy}.`
    : "Пока слои следуют из папок.";
  return (
    <div className="layers-notice">
      <p>
        {reason !== null && `${reason.replace(/\.$/, "")}. `}
        {outcome}
      </p>
      {children}
      {leadsToConsents ? (
        <button type="button" className="button-quiet" onClick={onConsents}>
          Открыть разрешения
        </button>
      ) : (
        knowledge?.state !== "not_sent" &&
        !signInFirst && (
          <button type="button" className="button-quiet" disabled={retrying} onClick={onRetry}>
            Повторить
          </button>
        )
      )}
    </div>
  );
}

/** The share of each layer in the project; a layer pressed leaves only its files in the list below. */
function LayerShares({ files, only, onOnly }: { files: FileMark[]; only: FileLayer | null; onOnly: (layer: FileLayer | null) => void }) {
  const shares = LAYERS.map((layer) => ({ ...layer, count: files.filter((file) => file.layer === layer.id).length }));
  return (
    <div className="layer-shares">
      <div aria-hidden="true" className="layer-bar">
        {shares.map(({ id, count }) => count > 0 && <span key={id} className={`layer-dot--${id}`} style={{ flexGrow: count }} />)}
      </div>
      <div role="group" aria-label="Показать слой" className="layer-legend">
        {shares.map(({ id, name, about, count }) => (
          <button key={id} type="button" className="layer-share" aria-pressed={only === id} title={about} onClick={() => onOnly(only === id ? null : id)}>
            <span aria-hidden="true" className={`layer-dot layer-dot--${id}`} />
            {name} <b>{count}</b>
          </button>
        ))}
      </div>
    </div>
  );
}

function folderNames({ path, whole }: LayerFolder): { name: string; of: string } {
  if (path === "") return { name: "Файлы в корне проекта", of: "файлов в корне проекта" };
  return whole ? { name: path, of: `папки ${path}` } : { name: `${path} — сами файлы`, of: `файлов в папке ${path}` };
}

/**
 * A folder and the layer most of its files have. The files of another layer are counted beside the name and come first
 * when it is unfolded, `room` of them at most. `files` are those the search and the chosen share leave of its `total`;
 * a layer chosen for the folder goes to them alone.
 */
function FolderRow({
  folder,
  files,
  total,
  unfolded,
  room,
  onToggle,
  onSet,
}: {
  folder: LayerFolder;
  files: FileMark[];
  total: number;
  unfolded: boolean;
  room: number;
  onToggle: () => void;
  onSet: SetLayer;
}) {
  const { name, of } = folderNames(folder);
  const layer = mainLayer(files);
  const waiting = files.filter((file) => file.layer === null).length;
  const strays = layer === null ? 0 : files.filter((file) => file.layer !== null && file.layer !== layer).length;
  const strayFirst = [...files].sort((a, b) => Number(a.layer === layer) - Number(b.layer === layer));
  return (
    <li className="layer-folder">
      <div className="layer-folder-head">
        <button type="button" className="layer-folder-name" aria-expanded={unfolded} title={folder.path || undefined} onClick={onToggle}>
          <span className="layer-folder-path">{name}</span>{" "}
          <span className="layer-folder-count">
            {files.length === total ? filesCounted(total) : `${files.length} из ${total}`}
            {strays > 0 && <span className="layer-stray"> · {strays} в другом слое</span>}
            {waiting > 0 && <span className="layer-stray"> · {waiting} без слоя</span>}
          </span>
        </button>
        <LayerSelect of={of} files={files} layer={layer} onSet={onSet} />
      </div>
      {unfolded && <FileRows files={strayFirst} label={name} room={room} folder={folder.path} common={layer} onSet={onSet} />}
    </li>
  );
}

/** The files as they are now, and as they were when folded: a layer changed here moves no folder, one a sync brought does. */
type Layers = { files: FileMark[]; folded: FileMark[] };

const sameMarks = (one: FileMark[], other: FileMark[]) => JSON.stringify(one) === JSON.stringify(other);

function samePaths(one: FileMark[], other: FileMark[]): boolean {
  const paths = new Set(one.map(({ path }) => path));
  return one.length === other.length && other.every(({ path }) => paths.has(path));
}

const toggled = (all: ReadonlySet<string>, one: string): ReadonlySet<string> => new Set(all.has(one) ? [...all].filter((other) => other !== one) : [...all, one]);

const NONE: ReadonlySet<string> = new Set();

/**
 * The settings' «Слои»: the share of each layer, then the project by folders, each with its layer; a folder unfolds to
 * its files with who set the layer of each. A layer changed, of a file or of a whole folder, is kept at once and is
 * stronger than Claude Code's. Above — why Claude Code has not marked the files, the files that wait and «Повторить», or
 * the way to the consents when it may not read the project (`allowed`); `withoutNotebook`: the window went on without
 * the notebook's sign-in, so no sync, and no marking, can run.
 */
export function LayersSettings({
  root,
  knowledge,
  allowed,
  withoutNotebook = false,
  onConsents,
}: {
  root: string;
  knowledge: KnowledgeStatus | null;
  allowed: boolean;
  withoutNotebook?: boolean;
  onConsents: () => void;
}) {
  const [layers, setLayers] = useState<Layers | null>(null);
  const [unread, setUnread] = useState<string | null>(null);
  const [refusal, setRefusal] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const [only, setOnly] = useState<FileLayer | null>(null);
  /** The folders the person unfolded and, since a search unfolds every one, those folded while it lasts. */
  const [open, setOpen] = useState(NONE);
  const [shut, setShut] = useState(NONE);
  const [retriedAt, setRetriedAt] = useState<string | null>(null);
  /** The app answers requests made at once in any order, so each waits for the one before: no answer is ever stale. */
  const previous = useRef<Promise<void>>(Promise.resolve());

  const told = JSON.stringify([knowledge?.state, knowledge?.finished_at, knowledge?.layers]);

  function inTurn(request: () => Promise<void>) {
    previous.current = previous.current.then(request);
  }

  function read() {
    inTurn(async () => {
      try {
        const files = await projectLayers(root);
        setLayers((before) => (before !== null && sameMarks(before.files, files) ? before : { files, folded: files }));
        setUnread(null);
      } catch (error) {
        setUnread(errorMessage(error));
      }
    });
  }

  /** Refused when one of the files is gone; the layers read again no longer offer it, so the next try goes through. */
  function change(paths: string[], layer: FileLayer) {
    inTurn(async () => {
      try {
        const files = await setFilesLayer(root, paths, layer);
        setLayers((before) => ({ files, folded: before !== null && samePaths(before.folded, files) ? before.folded : files }));
        setRefusal(null);
      } catch (error) {
        setRefusal(errorMessage(error));
        read();
      }
    });
  }

  useEffect(() => {
    read();
  }, [root, told]);

  async function retry() {
    setRetriedAt(told);
    try {
      await markLayersAgain(root);
    } catch (error) {
      setRetriedAt(null);
      setRefusal(errorMessage(error));
    }
  }

  const folded = layers?.folded;
  const folders = useMemo(() => foldersOf(folded ?? []), [folded]);
  const files = layers?.files ?? null;
  const waiting = files?.filter((file) => file.layer === null) ?? [];
  const wanted = query.trim().toLowerCase();
  const marks = new Map(files?.map((file) => [file.path, file]));
  const found = folders
    .map((folder) => ({
      folder,
      files: folder.files
        .flatMap((path) => marks.get(path) ?? [])
        .filter((file) => file.path.toLowerCase().includes(wanted) && (only === null || file.layer === only)),
    }))
    .filter((row) => row.files.length > 0);
  const isUnfolded = (path: string) => (wanted === "" ? open.has(path) : !shut.has(path));
  /** A search unfolds every folder it finds something in, so all of them together show as many files as one does. */
  const roomAt = (at: number) => {
    if (wanted === "") return MAX_SHOWN;
    const above = found.slice(0, at).filter((row) => isUnfolded(row.folder.path));
    return Math.max(0, MAX_SHOWN - above.reduce((sum, row) => sum + row.files.length, 0));
  };
  const unreadTold = knowledge?.layers?.state === "not_marked" && knowledge.layers.reason === unread;
  const failures = [unreadTold ? null : unread, refusal].filter((failure) => failure !== null);

  return (
    <section className="settings-section layers-settings">
      <MarkingNotice
        knowledge={knowledge}
        waiting={waiting.length > 0}
        allowed={allowed}
        withoutNotebook={withoutNotebook}
        retrying={retriedAt === told}
        onRetry={() => void retry()}
        onConsents={onConsents}
      >
        {waiting.length > 0 && <FileRows files={waiting} label="Ждут слоя" onSet={change} />}
      </MarkingNotice>
      {failures.map((failure) => (
        <p key={failure} role="alert" className="error">
          {failure}
        </p>
      ))}
      {files === null && unread === null && <p className="settings-sub">Читаю слои…</p>}
      {files !== null && (
        <>
          <LayerShares files={files} only={only} onOnly={setOnly} />
          <input
            type="search"
            className="layers-search"
            aria-label="Поиск по пути"
            placeholder="Поиск по пути"
            value={query}
            onChange={(event) => {
              setQuery(event.currentTarget.value);
              setShut(NONE);
            }}
          />
          {found.length === 0 && <p className="settings-sub">{files.length === 0 ? "В проекте нет файлов со слоями" : "Ничего не найдено"}</p>}
          <ul className="layer-folders" aria-label="Слои по папкам">
            {found.map(({ folder, files: left }, at) => (
              <FolderRow
                key={folder.path}
                folder={folder}
                files={left}
                total={folder.files.length}
                unfolded={isUnfolded(folder.path)}
                room={roomAt(at)}
                onToggle={() => (wanted === "" ? setOpen : setShut)((all) => toggled(all, folder.path))}
                onSet={change}
              />
            ))}
          </ul>
        </>
      )}
    </section>
  );
}
