import { FormEvent, ReactNode, useEffect, useId, useRef, useState } from "react";
import { createPortal } from "react-dom";

import { DocumentDraft } from "./api";
import { DiffView } from "./diffView";

/** The project's documents a draft may rewrite, read anew each time the window opens. */
export type Draftable = { state: "loading" } | { state: "listed"; paths: string[] } | { state: "failed"; message: string };

/** The draft in the window: `writing` while it goes to the project, `failure` when it did not. */
export type ShownDraft = { draft: DocumentDraft; writing: boolean; failure: string | null };

/**
 * Where the window is: a document is chosen (`path` is the one to start from, empty for none; `failure` is why the last
 * try was refused), the notebook writes it, or its draft is shown.
 */
export type DocStep =
  | { state: "choosing"; path: string; failure: string | null }
  | { state: "drafting"; path: string; wait: string; onStop: () => void }
  | ({ state: "draft"; onWrite: () => void; onRework: () => void } & ShownDraft);

type NewKind = "decision" | "spec" | "request" | "other";
type Numbering = { folder: string; mark: string; width: number };

const NEW_KINDS: [NewKind, string][] = [
  ["decision", "Решение"],
  ["spec", "Спецификация"],
  ["request", "Заявка"],
  ["other", "Другой"],
];
const NUMBERED: Partial<Record<NewKind, Numbering>> = {
  decision: { folder: "docs/adr/", mark: "", width: 4 },
  request: { folder: "docs/client/features/", mark: "F-", width: 3 },
};
const PLAIN_FOLDERS = { spec: "docs/specs/", other: "docs/" } as const;
const EXTENSION = ".md";

/**
 * «docs/adr/0003-» for the next decision, «docs/client/features/F-004-» for a request, a folder for the rest; a folder
 * alone while the project's documents, null then, are not known.
 */
export function newPathPrefix(kind: NewKind, paths: string[] | null): string {
  const numbering = NUMBERED[kind];
  if (numbering === undefined) return PLAIN_FOLDERS[kind as keyof typeof PLAIN_FOLDERS];
  const { folder, mark, width } = numbering;
  if (paths === null) return folder;
  const numbered = new RegExp(`^${folder}${mark}(\\d+)-`);
  const last = Math.max(0, ...paths.map((path) => Number(numbered.exec(path)?.[1] ?? 0)));
  return `${folder}${mark}${String(last + 1).padStart(width, "0")}-`;
}

const withExtension = (path: string) => (path.toLowerCase().endsWith(EXTENSION) ? path : `${path}${EXTENSION}`);
const lastSegment = (path: string) => path.slice(path.lastIndexOf("/") + 1);

/**
 * «Док» in one window over the chat, from the choice of a document through the notebook's work to its draft. Closed
 * while the notebook writes, it leaves the work going. Esc, «×» and a click beside it close it; over a draft they drop
 * it unwritten, as «Отказаться» does. Focus goes back where it was. It is drawn over the page, not in the chat's pane,
 * which is hidden while a document's tab is shown.
 */
export function DocWindow({
  step,
  draftable,
  mentioned,
  onDraft,
  onClose,
}: {
  step: DocStep;
  draftable: Draftable;
  /** The documents this chat speaks of, offered first. */
  mentioned: readonly string[];
  onDraft: (path: string) => void;
  onClose: () => void;
}) {
  const dialog = useRef<HTMLDivElement>(null);
  const onCloseRef = useRef(onClose);
  onCloseRef.current = onClose;

  useEffect(() => {
    const returnTo = document.activeElement as HTMLElement | null;
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") onCloseRef.current();
    };
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("keydown", onKey);
      returnTo?.focus?.();
    };
  }, []);

  /** The step's first thing to do is in focus: the primary button of a draft, else the window itself. */
  useEffect(() => {
    (dialog.current?.querySelector<HTMLElement>("[data-first]") ?? dialog.current)?.focus();
  }, [step.state]);

  const title = step.state === "draft" ? `Черновик: ${step.draft.path}` : "Документ из этого чата";
  return createPortal(
    <div className="modal-backdrop" onMouseDown={(event) => event.target === event.currentTarget && onClose()}>
      <div
        ref={dialog}
        role="dialog"
        aria-modal="true"
        aria-label={title}
        tabIndex={-1}
        className={step.state === "draft" ? "modal" : "modal doc-window"}
      >
        {step.state === "draft" ? (
          <DraftStep {...step} onDiscard={onClose} />
        ) : (
          <>
            <header className="report-window-head doc-window-head">
              <h2 className="report-window-title">{title}</h2>
              <button type="button" className="icon-button" aria-label="Закрыть" title="Закрыть" onClick={onClose}>
                ×
              </button>
            </header>
            {step.state === "drafting" ? (
              <DraftingStep {...step} onClose={onClose} />
            ) : (
              <ChoosingStep start={step.path} failure={step.failure} draftable={draftable} mentioned={mentioned} onDraft={onDraft} onClose={onClose} />
            )}
          </>
        )}
      </div>
    </div>,
    document.body,
  );
}

function ActionCard({
  name,
  checked,
  disabled = false,
  title,
  text,
  icon,
  onChoose,
}: {
  name: string;
  checked: boolean;
  disabled?: boolean;
  title: string;
  text: string;
  icon: string;
  onChoose: () => void;
}) {
  return (
    <label className="doc-action">
      <input type="radio" name={name} className="visually-hidden" aria-label={title} checked={checked} disabled={disabled} onChange={onChoose} />
      <svg aria-hidden="true" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
        <path d={icon} />
      </svg>
      <b>{title}</b>
      <span>{text}</span>
    </label>
  );
}

const DOCUMENT_ICON = "M14 3H6a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V9zM14 3v6h6M9 13h6M9 17h4";
const PLUS_ICON = "M12 5v14M5 12h14";

function ChoosingStep({
  start,
  failure,
  draftable,
  mentioned,
  onDraft,
  onClose,
}: {
  start: string;
  failure: string | null;
  draftable: Draftable;
  mentioned: readonly string[];
  onDraft: (path: string) => void;
  onClose: () => void;
}) {
  const names = useId();
  const paths = draftable.state === "listed" ? draftable.paths : [];
  /** What the person chose; until then it follows the path the window starts from. */
  const [chosen, setChosen] = useState<"update" | "create" | null>(null);
  const [existing, setExisting] = useState(start);
  const [kind, setKind] = useState<NewKind>("decision");
  /** The path of a new document as typed; null while it is the kind's folder and number alone. */
  const [typed, setTyped] = useState<string | null>(null);

  const listed = draftable.state === "listed";
  const startsNew = listed && (paths.length === 0 || (start !== "" && !paths.includes(start)));
  const action = chosen ?? (startsNew ? "create" : "update");
  const known = listed ? paths : null;
  const prefix = newPathPrefix(kind, known);
  const newPath = typed ?? (startsNew && start !== "" ? start : prefix);
  const named = lastSegment(newPath) !== "" && newPath.trim() !== prefix;
  const path = action === "update" ? (paths.includes(existing) ? existing : "") : named ? withExtension(newPath.trim()) : "";

  /** Another kind changes the folder and the number and keeps the name typed after them. */
  function chooseKind(next: NewKind) {
    const name = newPath.startsWith(prefix) ? newPath.slice(prefix.length) : "";
    setKind(next);
    setTyped(name === "" ? null : `${newPathPrefix(next, known)}${name}`);
  }

  function submit(event: FormEvent) {
    event.preventDefault();
    if (path !== "") onDraft(path);
  }

  const spoken = mentioned.filter((one) => paths.includes(one));
  const groups: [string, string[]][] = [
    ["Упоминались в этом чате", spoken],
    [spoken.length === 0 ? "Документы проекта" : "Остальные", paths.filter((one) => !spoken.includes(one))],
  ];
  return (
    <form className="doc-window-form" onSubmit={submit}>
      <div className="doc-window-body">
        {/* Above the choice: under a long list of documents it would be out of sight. */}
        {failure !== null && (
          <p role="alert" className="error">
            {failure}
          </p>
        )}
        <div role="radiogroup" aria-label="Что сделать" className="doc-actions">
          <ActionCard
            name={`${names}-action`}
            checked={action === "update"}
            disabled={listed && paths.length === 0}
            title="Обновить существующий"
            text="Блокнот перепишет его по разговору, вы увидите сравнение"
            icon={DOCUMENT_ICON}
            onChoose={() => setChosen("update")}
          />
          <ActionCard
            name={`${names}-action`}
            checked={action === "create"}
            title="Создать новый"
            text="Решение, спецификация или заявка"
            icon={PLUS_ICON}
            onChoose={() => setChosen("create")}
          />
        </div>
        {draftable.state === "loading" && (
          <p role="status" className="chat-prepared-note">
            Ищу документы проекта…
          </p>
        )}
        {draftable.state === "failed" && (
          <p role="alert" className="error">
            Список документов не получен: {draftable.message}
          </p>
        )}
        {action === "update" &&
          groups.map(
            ([name, documents]) =>
              documents.length > 0 && (
                <div key={name} role="radiogroup" aria-label={name} className="doc-list">
                  <p className="doc-list-name">{name}</p>
                  {documents.map((one) => (
                    <label key={one} className="doc-option">
                      <input
                        type="radio"
                        name={`${names}-document`}
                        className="visually-hidden"
                        aria-label={one}
                        checked={existing === one}
                        onChange={() => setExisting(one)}
                      />
                      <b>{lastSegment(one)}</b>
                      <span>{one}</span>
                    </label>
                  ))}
                </div>
              ),
          )}
        {action === "create" && (
          <div className="doc-new">
            <div role="radiogroup" aria-label="Вид документа" className="segmented">
              {NEW_KINDS.map(([name, label]) => (
                <button key={name} type="button" role="radio" aria-checked={kind === name} className="segmented-item" onClick={() => chooseKind(name)}>
                  {label}
                </button>
              ))}
            </div>
            <label htmlFor={`${names}-path`}>Путь документа</label>
            <input id={`${names}-path`} value={newPath} disabled={draftable.state === "loading"} spellCheck={false} onChange={(event) => setTyped(event.currentTarget.value)} />
            <p className="chat-prepared-note">{named ? `Файл: ${path}` : "Допишите имя файла после папки"}</p>
          </div>
        )}
      </div>
      <Foot>
        <button type="button" className="button-quiet" onClick={onClose}>
          Отмена
        </button>
        <button type="submit" className="button-primary" disabled={path === ""}>
          Оформить
        </button>
      </Foot>
    </form>
  );
}

function DraftingStep({ path, wait, onStop, onClose }: { path: string; wait: string; onStop: () => void; onClose: () => void }) {
  return (
    <>
      <div className="doc-window-body">
        <p className="modal-path">{path}</p>
        <p role="status" className="chat-wait">
          {wait}
        </p>
        <p className="chat-prepared-note">Окно можно закрыть: работа продолжится, ход виден справа, а черновик откроется сам.</p>
      </div>
      <Foot>
        <button type="button" className="button-quiet" onClick={onStop}>
          Остановить
        </button>
        <button type="button" className="button-quiet" onClick={onClose}>
          Свернуть
        </button>
      </Foot>
    </>
  );
}

function Foot({ children }: { children: ReactNode }) {
  return <footer className="doc-window-foot">{children}</footer>;
}

/**
 * A document the notebook wrote, shown with its warnings before anything changes in the project as its diff against the
 * file: a new one all added. «Записать» writes it; «Доработать» goes back to the discussion and «Отказаться» drops it,
 * both without writing.
 */
function DraftStep({
  draft,
  writing,
  failure,
  onWrite,
  onRework,
  onDiscard,
}: ShownDraft & { onWrite: () => void; onRework: () => void; onDiscard: () => void }) {
  return (
    <>
      <header className="modal-head">
        <div>
          <p className="modal-path">{draft.path}</p>
          <span className="draft-badge">{draft.base_hash === null ? "новый документ" : "обновление документа"}</span>
        </div>
      </header>
      {draft.warnings.map((warning) => (
        <p key={warning} className="hint draft-warning">
          {warning}
        </p>
      ))}
      {failure !== null && (
        <p role="alert" className="error">
          {failure}
        </p>
      )}
      <div className="modal-text draft-diff">
        <DiffView blocks={draft.diff} path={draft.path} />
      </div>
      <div className="draft-actions">
        <button data-first type="button" disabled={writing} onClick={onWrite}>
          {writing ? "Записываю…" : "Записать"}
        </button>
        <button type="button" disabled={writing} onClick={onRework}>
          Доработать
        </button>
        <button type="button" disabled={writing} onClick={onDiscard}>
          Отказаться
        </button>
      </div>
    </>
  );
}
