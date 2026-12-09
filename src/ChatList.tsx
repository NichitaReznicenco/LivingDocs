import { KeyboardEvent, useEffect, useId, useRef, useState } from "react";

import {
  ChatEntry,
  archiveChat,
  createChat,
  deleteChat,
  errorMessage,
  listChats,
  renameChat,
} from "./api";
import { ConfirmDialog } from "./ConfirmDialog";

/** Typing a search fires a change per keystroke; each lookup reads every chat of the project. */
const TYPING_PAUSE_MS = 250;
const DAY_MS = 24 * 60 * 60 * 1000;

const startOfDay = (date: Date) => new Date(date.getFullYear(), date.getMonth(), date.getDate()).getTime();

/** «Сегодня», «Вчера», else the date in Russian: «7 декабря», with the year when it is not this one. */
function dayLabel(iso: string, now: Date): string {
  const moment = new Date(iso);
  const days = Math.round((startOfDay(now) - startOfDay(moment)) / DAY_MS);
  if (days === 0) return "Сегодня";
  if (days === 1) return "Вчера";
  const sameYear = moment.getFullYear() === now.getFullYear();
  return moment.toLocaleDateString("ru-RU", { day: "numeric", month: "long", year: sameYear ? undefined : "numeric" });
}

/** Consecutive chats of one day, in the order the backend sent them (newest last remark first). */
function groupByDay(chats: ChatEntry[], now: Date): { label: string; chats: ChatEntry[] }[] {
  const groups: { label: string; chats: ChatEntry[] }[] = [];
  for (const entry of chats) {
    const label = dayLabel(entry.last_at, now);
    const last = groups[groups.length - 1];
    if (last && last.label === label) last.chats.push(entry);
    else groups.push({ label, chats: [entry] });
  }
  return groups;
}

type Listing = { root: string; text: string; archived: boolean; chats: ChatEntry[] };

function RenameField({ title, onSave, onCancel }: { title: string; onSave: (title: string) => void; onCancel: () => void }) {
  const [value, setValue] = useState(title);
  const finished = useRef(false);

  function finish(save: boolean) {
    if (finished.current) return;
    finished.current = true;
    if (save) onSave(value);
    else onCancel();
  }

  function handleKey(event: KeyboardEvent<HTMLInputElement>) {
    if (event.key === "Enter") finish(true);
    else if (event.key === "Escape") finish(false);
  }

  return (
    <input
      autoFocus
      className="chat-rename"
      aria-label="Название чата"
      value={value}
      onFocus={(event) => event.currentTarget.select()}
      onChange={(event) => setValue(event.currentTarget.value)}
      onKeyDown={handleKey}
      onBlur={() => finish(true)}
    />
  );
}

/**
 * The project's chats for the «Чаты» tab: a search by name and text, «Активные» / «Архив», and inside each the chats
 * grouped by the day of their last message. A double click (or F2) renames a chat in place; «В архив» / «Вернуть» and
 * «Удалить» (after «Вы точно уверены?») sit beside it. It asks again when `refresh` changes, and tells the window what
 * it did through `onChanged`, `onDeleted` and `onOpen`.
 */
export function ChatList({
  root,
  openId,
  refresh,
  onOpen,
  onChanged,
  onDeleted,
}: {
  root: string;
  openId: string | null;
  refresh: number;
  onOpen: (id: string) => void;
  onChanged: () => void;
  onDeleted: (id: string) => void;
}) {
  const project = root.trim();
  const groupIds = useId();
  const [typed, setTyped] = useState("");
  const [text, setText] = useState("");
  const [archived, setArchived] = useState(false);
  const [listing, setListing] = useState<Listing | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const [renaming, setRenaming] = useState<string | null>(null);
  const [deleting, setDeleting] = useState<ChatEntry | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (typed.trim() === text) return;
    const timer = setTimeout(() => setText(typed.trim()), TYPING_PAUSE_MS);
    return () => clearTimeout(timer);
  }, [typed, text]);

  useEffect(() => {
    if (project === "") return;
    let cancelled = false;
    listChats(project, text, archived)
      .then((chats) => {
        if (cancelled) return;
        setFailure(null);
        setListing({ root: project, text, archived, chats });
      })
      .catch((error) => {
        if (!cancelled) setFailure(errorMessage(error));
      });
    return () => {
      cancelled = true;
    };
  }, [project, text, archived, refresh]);

  async function act(run: () => Promise<void>) {
    setFailure(null);
    try {
      await run();
    } catch (error) {
      setFailure(errorMessage(error));
    }
  }

  const create = () =>
    act(async () => {
      const entry = await createChat(project);
      onOpen(entry.id);
      onChanged();
    });

  const rename = (entry: ChatEntry, title: string) => {
    setRenaming(null);
    if (title.trim() === entry.title) return;
    void act(async () => {
      await renameChat(project, entry.id, title.trim());
      onChanged();
    });
  };

  const archive = (entry: ChatEntry, toArchive: boolean) =>
    act(async () => {
      await archiveChat(project, entry.id, toArchive);
      onChanged();
    });

  async function confirmDelete(entry: ChatEntry) {
    setBusy(true);
    await act(async () => {
      await deleteChat(project, entry.id);
      onDeleted(entry.id);
    });
    setBusy(false);
    setDeleting(null);
  }

  const shown = listing !== null && listing.root === project && listing.text === text && listing.archived === archived;
  const groups = shown ? groupByDay(listing.chats, new Date()) : [];
  const empty = shown && listing.chats.length === 0;

  return (
    <section aria-label="Чаты проекта" className="chats">
      <div className="chats-tools">
        <input
          type="search"
          className="chats-search"
          aria-label="Поиск по чатам"
          placeholder="Поиск по чатам"
          title="Ищет по названию и тексту"
          value={typed}
          onChange={(event) => setTyped(event.currentTarget.value)}
        />
        <button type="button" className="button-primary chats-new" disabled={project === ""} onClick={() => void create()}>
          Новый чат
        </button>
      </div>
      <div role="radiogroup" aria-label="Показать чаты" className="segmented chats-segments">
        {(
          [
            [false, "Активные"],
            [true, "Архив"],
          ] as const
        ).map(([value, label]) => (
          <button
            key={label}
            type="button"
            role="radio"
            aria-checked={archived === value}
            className="segmented-item"
            onClick={() => setArchived(value)}
          >
            {label}
          </button>
        ))}
      </div>
      {failure !== null && (
        <p role="alert" className="error">
          {failure}
        </p>
      )}
      {empty && <p className="files-note">{text === "" ? (archived ? "В архиве пусто" : "Чатов пока нет") : "Ничего не найдено"}</p>}
      {groups.map((group, index) => (
        <div key={group.label} role="group" aria-labelledby={`${groupIds}-${index}`} className="chat-group">
          <h3 id={`${groupIds}-${index}`} className="chat-group-title">
            {group.label}
          </h3>
          <ul className="chat-list">
            {group.chats.map((entry) => (
              <li key={entry.id} className="chat-row">
                {renaming === entry.id ? (
                  <RenameField title={entry.title} onSave={(title) => rename(entry, title)} onCancel={() => setRenaming(null)} />
                ) : (
                  <button
                    type="button"
                    className="chat-list-item"
                    aria-current={entry.id === openId ? "true" : undefined}
                    title="Двойной клик — переименовать"
                    onClick={() => onOpen(entry.id)}
                    onDoubleClick={() => setRenaming(entry.id)}
                    onKeyDown={(event) => event.key === "F2" && setRenaming(entry.id)}
                  >
                    <span className="chat-list-title">{entry.title}</span>
                  </button>
                )}
                <span className="chat-actions">
                  <button
                    type="button"
                    className="chat-action"
                    aria-label={`${entry.archived ? "Вернуть" : "В архив"} «${entry.title}»`}
                    onClick={() => void archive(entry, !entry.archived)}
                  >
                    {entry.archived ? "Вернуть" : "В архив"}
                  </button>
                  <button
                    type="button"
                    className="chat-action chat-action--danger"
                    aria-label={`Удалить «${entry.title}»`}
                    onClick={() => setDeleting(entry)}
                  >
                    Удалить
                  </button>
                </span>
              </li>
            ))}
          </ul>
        </div>
      ))}
      {deleting && (
        <ConfirmDialog
          message={`Чат «${deleting.title}» удалится без возврата. Документы, оформленные из него, останутся в проекте.`}
          confirmLabel="Удалить"
          busy={busy}
          onConfirm={() => void confirmDelete(deleting)}
          onCancel={() => setDeleting(null)}
        />
      )}
    </section>
  );
}
