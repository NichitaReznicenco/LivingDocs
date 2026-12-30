import { KeyboardEvent, RefObject, useEffect, useId, useLayoutEffect, useRef, useState } from "react";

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
const SLIDE_MS = 220;

/**
 * Slides each chat row from where it stood to its new place when the order changes, e.g. a chat asked again moving
 * up to «Сегодня». Places are measured against the list itself, so scrolling between orders does not count; a hidden
 * list and a system asking for less motion get no slide.
 */
function useSlidingRows(list: RefObject<HTMLElement | null>, order: string) {
  const places = useRef(new Map<string, number>());
  useLayoutEffect(() => {
    const box = list.current;
    if (!box || box.offsetHeight === 0) return;
    const top = box.getBoundingClientRect().top;
    const rows = [...box.querySelectorAll<HTMLElement>("[data-chat]")];
    const next = new Map(rows.map((row) => [row.dataset.chat ?? "", row.getBoundingClientRect().top - top]));
    const calm = typeof window.matchMedia === "function" && window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    for (const row of rows) {
      const was = places.current.get(row.dataset.chat ?? "");
      const now = next.get(row.dataset.chat ?? "") ?? 0;
      if (calm || was === undefined || was === now || typeof row.animate !== "function") continue;
      row.animate([{ transform: `translateY(${was - now}px)` }, { transform: "none" }], {
        duration: SLIDE_MS,
        easing: "cubic-bezier(0.2, 0.8, 0.2, 1)",
      });
    }
    places.current = next;
  }, [list, order]);
}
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

type Listing = { root: string; text: string; chats: ChatEntry[] };

/** The chat in the rename field; `fresh` is one just made, whose name «Новый чат» is only offered. */
type Renaming = { id: string; fresh: boolean };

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
 * The «⋯» button of a chat row and its menu: «Переименовать», «В архив», «Удалить». The menu is fixed under the button
 * so the scrolling list never clips it; Escape, a click outside, Tab and a choice close it.
 */
function RowMenu({ onRename, onArchive, onDelete }: { onRename: () => void; onArchive: () => void; onDelete: () => void }) {
  const [anchor, setAnchor] = useState<{ top: number; right: number } | null>(null);
  const toggle = useRef<HTMLButtonElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const open = anchor !== null;

  useEffect(() => {
    if (!open) return;
    menu.current?.querySelector<HTMLElement>('[role="menuitem"]')?.focus();
    const onPointer = (event: MouseEvent) => {
      const target = event.target as Node;
      if (!menu.current?.contains(target) && !toggle.current?.contains(target)) setAnchor(null);
    };
    const onKey = (event: globalThis.KeyboardEvent) => {
      if (event.key !== "Escape") return;
      setAnchor(null);
      toggle.current?.focus();
    };
    document.addEventListener("mousedown", onPointer);
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("mousedown", onPointer);
      document.removeEventListener("keydown", onKey);
    };
  }, [open]);

  function choose(action: () => void) {
    setAnchor(null);
    toggle.current?.focus();
    action();
  }

  function handleKey(event: KeyboardEvent<HTMLDivElement>) {
    const items = Array.from(event.currentTarget.querySelectorAll<HTMLElement>('[role="menuitem"]'));
    const at = items.indexOf(document.activeElement as HTMLElement);
    const move = (index: number) => {
      event.preventDefault();
      items[(index + items.length) % items.length]?.focus();
    };
    if (event.key === "ArrowDown") move(at + 1);
    else if (event.key === "ArrowUp") move(at - 1);
    else if (event.key === "Home") move(0);
    else if (event.key === "End") move(items.length - 1);
    else if (event.key === "Tab") setAnchor(null);
  }

  function handleToggle() {
    if (open) {
      setAnchor(null);
      return;
    }
    const rect = toggle.current?.getBoundingClientRect();
    setAnchor({ top: (rect?.bottom ?? 0) + 4, right: window.innerWidth - (rect?.right ?? 0) });
  }

  return (
    <span className={`chat-actions${open ? " is-open" : ""}`}>
      <button
        ref={toggle}
        type="button"
        className="chat-action"
        aria-label="Действия с чатом"
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={handleToggle}
      >
        <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.6" strokeLinecap="round">
          <path d="M5 12h.01M12 12h.01M19 12h.01" />
        </svg>
      </button>
      {open && (
        <div ref={menu} role="menu" aria-label="Действия с чатом" className="chat-menu" style={{ top: anchor.top, right: anchor.right }} onKeyDown={handleKey}>
          <button type="button" role="menuitem" className="chat-menu-item" onClick={() => choose(onRename)}>
            Переименовать
          </button>
          <button type="button" role="menuitem" className="chat-menu-item" onClick={() => choose(onArchive)}>
            В архив
          </button>
          <button type="button" role="menuitem" className="chat-menu-item chat-menu-item--danger" onClick={() => choose(onDelete)}>
            Удалить
          </button>
        </div>
      )}
    </span>
  );
}

/**
 * The project's active chats for the «Чаты» tab: a search by name and text, and the chats grouped by the day of their
 * last message. «Новый чат» makes a chat and offers its name in the rename field at once, the same field a double
 * click (or F2) and the «⋯» menu open; the menu also holds «В архив» and «Удалить» (after «Вы точно уверены?»).
 * Archived chats are kept in the settings. It asks again when `refresh` changes, and tells the window what it did
 * through `onChanged`, `onDeleted` and `onOpen`.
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
  const [listing, setListing] = useState<Listing | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const [renaming, setRenaming] = useState<Renaming | null>(null);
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
    listChats(project, text, false)
      .then((chats) => {
        if (cancelled) return;
        setFailure(null);
        setListing({ root: project, text, chats });
      })
      .catch((error) => {
        if (!cancelled) setFailure(errorMessage(error));
      });
    return () => {
      cancelled = true;
    };
  }, [project, text, refresh]);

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
      setTyped("");
      setText("");
      setListing((current) => ({
        root: project,
        text: "",
        chats: [entry, ...(current?.root === project && current.text === "" ? current.chats.filter((other) => other.id !== entry.id) : [])],
      }));
      setRenaming({ id: entry.id, fresh: true });
      onOpen(entry.id);
      onChanged();
    });

  const rename = (entry: ChatEntry, title: string, fresh: boolean) => {
    setRenaming(null);
    const named = title.trim();
    if (named === entry.title || (fresh && named === "")) return;
    void act(async () => {
      await renameChat(project, entry.id, named);
      if (named !== "") {
        setListing((current) =>
          current && { ...current, chats: current.chats.map((other) => (other.id === entry.id ? { ...other, title: named } : other)) },
        );
      }
      onChanged();
    });
  };

  const archive = (entry: ChatEntry) =>
    act(async () => {
      await archiveChat(project, entry.id, true);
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

  const shown = listing !== null && listing.root === project && listing.text === text;
  const groups = shown ? groupByDay(listing.chats, new Date()) : [];
  const empty = shown && listing.chats.length === 0;
  const box = useRef<HTMLElement>(null);
  useSlidingRows(box, groups.map((group) => `${group.label}:${group.chats.map((entry) => entry.id).join(",")}`).join("|"));

  return (
    <section ref={box} aria-label="Чаты проекта" className="chats">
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
      {failure !== null && (
        <p role="alert" className="error">
          {failure}
        </p>
      )}
      {empty && <p className="files-note">{text === "" ? "Чатов пока нет" : "Ничего не найдено"}</p>}
      {groups.map((group, index) => (
        <div key={group.label} role="group" aria-labelledby={`${groupIds}-${index}`} className="chat-group">
          <h3 id={`${groupIds}-${index}`} className="chat-group-title">
            {group.label}
          </h3>
          <ul className="chat-list">
            {group.chats.map((entry) => (
              <li key={entry.id} data-chat={entry.id} className="chat-row">
                {renaming?.id === entry.id ? (
                  <RenameField
                    title={entry.title}
                    onSave={(title) => rename(entry, title, renaming.fresh)}
                    onCancel={() => setRenaming(null)}
                  />
                ) : (
                  <>
                    <button
                      type="button"
                      className="chat-list-item"
                      aria-current={entry.id === openId ? "true" : undefined}
                      title="Двойной клик — переименовать"
                      onClick={() => onOpen(entry.id)}
                      onDoubleClick={() => setRenaming({ id: entry.id, fresh: false })}
                      onKeyDown={(event) => event.key === "F2" && setRenaming({ id: entry.id, fresh: false })}
                    >
                      <span className="chat-list-title">{entry.title}</span>
                    </button>
                    <RowMenu
                      onRename={() => setRenaming({ id: entry.id, fresh: false })}
                      onArchive={() => void archive(entry)}
                      onDelete={() => setDeleting(entry)}
                    />
                  </>
                )}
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
