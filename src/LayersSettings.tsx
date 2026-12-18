import { useEffect, useRef, useState } from "react";

import { FileLayer, FileMark, KnowledgeStatus, errorMessage, markLayersAgain, projectLayers, setFileLayer } from "./api";

const LAYERS: { id: FileLayer; name: string }[] = [
  { id: "client", name: "Заказчик" },
  { id: "docs", name: "Техдок" },
  { id: "code", name: "Код" },
  { id: "none", name: "Вне слоёв" },
];

const AUTHORS: Record<NonNullable<FileMark["by"]>, string> = {
  claude_code: "Claude Code",
  person: "вручную",
  folder: "по папке",
};

/** A longer list would make the window slow; the search narrows it. */
const MAX_SHOWN = 200;

/** A PDF is never code: its text goes to a documentation package. */
const layersFor = (path: string) => (path.toLowerCase().endsWith(".pdf") ? LAYERS.filter(({ id }) => id !== "code") : LAYERS);

function tally(files: FileMark[]): string {
  const count = (layer: FileLayer | null) => files.filter((file) => file.layer === layer).length;
  const unmarked = count(null);
  const counts = `Заказчик: ${count("client")}, техдок: ${count("docs")}, код: ${count("code")}, вне слоёв: ${count("none")}`;
  return unmarked > 0 ? `${counts}, не размечено: ${unmarked}` : counts;
}

/**
 * Why files have no layer of Claude Code's and what the person can do about it; nothing when all is marked. Without the
 * notebook no sync runs, and new files are marked only before one, so «Повторить» would do nothing: the notice says
 * the sign-in is needed instead.
 */
function MarkingNotice({
  knowledge,
  waiting,
  allowed,
  withoutNotebook,
  retrying,
  onRetry,
  onConsents,
}: {
  knowledge: KnowledgeStatus | null;
  waiting: boolean;
  allowed: boolean;
  withoutNotebook: boolean;
  retrying: boolean;
  onRetry: () => void;
  onConsents: () => void;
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

function LayerRow({ file, onChange }: { file: FileMark; onChange: (layer: FileLayer) => void }) {
  const slash = file.path.lastIndexOf("/");
  return (
    <li className="layer-row">
      <span className="layer-file" title={file.path}>
        <span className="layer-name">{file.path.slice(slash + 1)}</span>
        <span className="layer-origin">
          <span className="layer-folder">{slash === -1 ? "корень проекта" : file.path.slice(0, slash)}</span>
          <span className="layer-author"> · {file.by === null ? "ждёт разметки" : AUTHORS[file.by]}</span>
        </span>
      </span>
      <select
        className={`layer-select layer-select--${file.layer ?? "unmarked"}`}
        aria-label={`Слой ${file.path}`}
        value={file.layer ?? ""}
        onChange={(event) => onChange(event.currentTarget.value as FileLayer)}
      >
        {file.layer === null && (
          <option value="" disabled>
            Не размечен
          </option>
        )}
        {layersFor(file.path).map(({ id, name }) => (
          <option key={id} value={id}>
            {name}
          </option>
        ))}
      </select>
    </li>
  );
}

/**
 * The settings' «Слои»: how many files each layer holds, the files waiting for a mark first, each with its layer and
 * who set it. A changed layer is kept at once and is stronger than Claude Code's. Above the list — why Claude Code has
 * not marked the files and «Повторить», or the way to the consents when it may not read the project (`allowed`);
 * `withoutNotebook`: the window went on without the notebook's sign-in, so no sync, and no marking, can run.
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
  const [files, setFiles] = useState<FileMark[] | null>(null);
  const [unread, setUnread] = useState<string | null>(null);
  const [refusal, setRefusal] = useState<string | null>(null);
  const [query, setQuery] = useState("");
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
        setFiles(await projectLayers(root));
        setUnread(null);
      } catch (error) {
        setUnread(errorMessage(error));
      }
    });
  }

  function change(path: string, layer: FileLayer) {
    inTurn(async () => {
      try {
        setFiles(await setFileLayer(root, path, layer));
        setRefusal(null);
      } catch (error) {
        setRefusal(errorMessage(error));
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

  const wanted = query.trim().toLowerCase();
  const found = files?.filter((file) => file.path.toLowerCase().includes(wanted)) ?? [];
  const unreadTold = knowledge?.layers?.state === "not_marked" && knowledge.layers.reason === unread;
  const failures = [unreadTold ? null : unread, refusal].filter((failure) => failure !== null);

  return (
    <section className="settings-section layers-settings">
      <MarkingNotice
        knowledge={knowledge}
        waiting={files?.some((file) => file.layer === null) ?? false}
        allowed={allowed}
        withoutNotebook={withoutNotebook}
        retrying={retriedAt === told}
        onRetry={() => void retry()}
        onConsents={onConsents}
      />
      {failures.map((failure) => (
        <p key={failure} role="alert" className="error">
          {failure}
        </p>
      ))}
      {files === null && unread === null && <p className="settings-sub">Читаю слои…</p>}
      {files !== null && (
        <>
          <p className="settings-sub">{tally(files)}</p>
          <input
            type="search"
            className="layers-search"
            aria-label="Поиск по пути"
            placeholder="Поиск по пути"
            value={query}
            onChange={(event) => setQuery(event.currentTarget.value)}
          />
          {found.length === 0 && <p className="settings-sub">{files.length === 0 ? "В проекте нет файлов со слоями" : "Ничего не найдено"}</p>}
          <ul className="layers-list" aria-label="Файлы по слоям">
            {found.slice(0, MAX_SHOWN).map((file) => (
              <LayerRow
                key={file.path}
                file={file}
                onChange={(layer) => change(file.path, layer)}
              />
            ))}
          </ul>
          {found.length > MAX_SHOWN && (
            <p className="settings-sub">
              Показаны первые {MAX_SHOWN} из {found.length} — уточните поиск
            </p>
          )}
        </>
      )}
    </section>
  );
}
