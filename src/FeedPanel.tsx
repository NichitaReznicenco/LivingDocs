import { convertFileSrc } from "@tauri-apps/api/core";
import { useEffect, useRef, useState } from "react";

import {
  FeedItem,
  FeedKind,
  MediaKind,
  Settings,
  deleteFeedItem,
  errorMessage,
  generateInfographic,
  generatePodcast,
  generateVideo,
  isCommandError,
  mediaState,
  mediaSupported,
  openCreated,
  openFile,
  projectFeed,
} from "./api";
import { ConfirmDialog } from "./ConfirmDialog";
import { DocumentModal, Opened } from "./DocumentModal";
import { formatElapsed, useElapsedSeconds } from "./elapsed";

/** `resumed`: a generation this window did not start (it was reloaded meanwhile), so its start time is unknown. */
type Run =
  | { state: "idle" }
  | { state: "generating"; kind: MediaKind }
  | { state: "resumed"; kind: MediaKind }
  | { state: "failed"; message: string; notSynced: boolean };

type KindInfo = {
  short: string;
  full: string;
  running: string;
  usually: string;
  generate: (root: string) => Promise<unknown>;
};

const RESUMED_POLL_MS = 3000;
const RFC3339_MOMENT = /^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2})/;

const MEDIA: Record<MediaKind, KindInfo> = {
  infographic: {
    short: "Инфо",
    full: "Инфографика",
    running: "Инфографика генерируется",
    usually: "обычно 2–3 минуты",
    generate: generateInfographic,
  },
  podcast: { short: "Подкаст", full: "Подкаст", running: "Подкаст генерируется", usually: "обычно 10–30 минут", generate: generatePodcast },
  video: { short: "Видео", full: "Видео", running: "Видео генерируется", usually: "обычно 5–15 минут", generate: generateVideo },
};

const KIND_NAMES: Record<FeedKind, string> = {
  infographic: "Инфографика",
  podcast: "Подкаст",
  video: "Видео",
  report: "Сверка",
  summary: "Сводка",
  document: "Документ",
};

const KIND_ICONS: Record<FeedKind, string> = {
  infographic: "M4 20V10M10 20V4M16 20v-7M22 20H2",
  podcast: "M12 3a3 3 0 0 0-3 3v6a3 3 0 0 0 6 0V6a3 3 0 0 0-3-3zM5 11a7 7 0 0 0 14 0M12 18v3",
  video: "M3 6h12a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H3zM17 10l5-3v10l-5-3",
  report: "M9 12l2 2 4-4M5 3h14v18H5z",
  summary: "M4 6h16M4 12h16M4 18h10",
  document: "M6 3h9l4 4v14H6zM14 3v5h5",
};

const NO_ITEMS: FeedItem[] = [];

const isMedia = (kind: FeedKind): kind is MediaKind => kind === "infographic" || kind === "podcast" || kind === "video";

function lastSegment(path: string): string {
  return path.split(/[\\/]/).filter(Boolean).pop() ?? path;
}

/** The card's moment read off the backend's local time as written: whether it is today, and how it is shown. */
function momentOf(at: string, now: Date): { today: boolean; label: string } {
  const parts = RFC3339_MOMENT.exec(at);
  if (parts === null) return { today: false, label: at };
  const [, year, month, day, hour, minute] = parts;
  const today = Number(year) === now.getFullYear() && Number(month) === now.getMonth() + 1 && Number(day) === now.getDate();
  return { today, label: today ? `${hour}:${minute}` : `${day}.${month} ${hour}:${minute}` };
}

/** Asked again on every provider switch; unknown counts as unsupported, so the media buttons stay hidden. */
function useMediaSupported(provider: Settings["provider"] | null): boolean {
  const [supported, setSupported] = useState(false);

  useEffect(() => {
    setSupported(false);
    if (provider === null) return;
    let cancelled = false;
    mediaSupported()
      .then((answer) => {
        if (!cancelled) setSupported(answer);
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [provider]);

  return supported;
}

function FeedIcon({ kind }: { kind: FeedKind }) {
  return (
    <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
      <path d={KIND_ICONS[kind]} />
    </svg>
  );
}

/** A media file over the window: image, audio or video through the asset protocol; Esc, the button and the backdrop close it. */
function MediaViewer({ item, onClose }: { item: FeedItem & { kind: MediaKind }; onClose: () => void }) {
  const closeButton = useRef<HTMLButtonElement>(null);
  const onCloseRef = useRef(onClose);
  onCloseRef.current = onClose;
  const source = convertFileSrc(item.path);
  const title = KIND_NAMES[item.kind];

  useEffect(() => {
    const returnTo = document.activeElement as HTMLElement | null;
    closeButton.current?.focus();
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") onCloseRef.current();
    };
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("keydown", onKey);
      returnTo?.focus?.();
    };
  }, []);

  return (
    <div className="modal-backdrop" onMouseDown={(event) => event.target === event.currentTarget && onClose()}>
      <div role="dialog" aria-modal="true" aria-label={title} className="modal media-viewer">
        <header className="modal-head">
          <p className="modal-path" title={item.path}>
            {title} · {lastSegment(item.path)}
          </p>
          <button ref={closeButton} type="button" className="modal-close" onClick={onClose}>
            Закрыть
          </button>
        </header>
        {item.kind === "infographic" && <img src={source} alt={title} />}
        {item.kind === "podcast" && <audio controls preload="metadata" src={source} aria-label={title} />}
        {item.kind === "video" && <video controls preload="metadata" src={source} aria-label={title} />}
      </div>
    </div>
  );
}

function deleteWarning(item: FeedItem): string {
  const name = lastSegment(item.path);
  return isMedia(item.kind)
    ? `Файл «${name}» будет удалён из данных приложения без возврата.`
    : `Файл будет удалён из проекта без возврата: ${item.path}.`;
}

/**
 * The right column: the actions that make something, and below them everything made in the project by day, read
 * from disk on every show. `actionsSlot` hands out the row's slot for the chat's own actions; `running` is what the chat
 * is generating now, shown first with the media run; `refresh` counts the window's requests to read the feed again.
 * One media run goes at a time whatever its kind; `blocked` holds it while the provider choice is still being saved.
 */
export function FeedPanel({
  root,
  provider,
  blocked = false,
  refresh = 0,
  running = null,
  actionsSlot,
  onOpenChat,
  onDeleted,
}: {
  root: string;
  provider: Settings["provider"] | null;
  blocked?: boolean;
  refresh?: number;
  running?: string | null;
  actionsSlot?: (element: HTMLElement | null) => void;
  onOpenChat: (chat: string) => void;
  /** Hears of each thing deleted, so a chat holding a deleted summary can be read again. */
  onDeleted?: (item: FeedItem) => void;
}) {
  const supported = useMediaSupported(provider);
  const [run, setRun] = useState<Run>({ state: "idle" });
  const [items, setItems] = useState<FeedItem[]>(NO_ITEMS);
  const [loadFailure, setLoadFailure] = useState<string | null>(null);
  const [rereads, setRereads] = useState(0);
  const [deleting, setDeleting] = useState<FeedItem | null>(null);
  const [deletingBusy, setDeletingBusy] = useState(false);
  const [deleteFailure, setDeleteFailure] = useState<string | null>(null);
  const [opened, setOpened] = useState<Opened | null>(null);
  const [playing, setPlaying] = useState<(FeedItem & { kind: MediaKind }) | null>(null);
  const lastOpen = useRef(0);
  const runsStarted = useRef(0);
  const requestedRoot = root.trim();
  const generating = run.state === "generating";
  const busy = generating || run.state === "resumed";
  const elapsed = useElapsedSeconds(generating);
  const reread = () => setRereads((count) => count + 1);

  useEffect(() => {
    setItems(NO_ITEMS);
    setLoadFailure(null);
    setDeleteFailure(null);
  }, [requestedRoot, provider]);

  useEffect(() => {
    if (requestedRoot === "") return;
    let cancelled = false;
    projectFeed(requestedRoot)
      .then((found) => {
        if (cancelled) return;
        setItems(found);
        setLoadFailure(null);
      })
      .catch((failure) => {
        if (!cancelled) setLoadFailure(errorMessage(failure));
      });
    return () => {
      cancelled = true;
    };
  }, [requestedRoot, provider, refresh, rereads]);

  useEffect(() => {
    if (!supported || provider === null || requestedRoot === "") {
      setRun((current) => (current.state === "resumed" ? { state: "idle" } : current));
      return;
    }
    const runsAtStart = runsStarted.current;
    let cancelled = false;
    let resuming = false;
    let poll: ReturnType<typeof setTimeout> | undefined;
    const stale = () => cancelled || runsStarted.current !== runsAtStart;

    function look() {
      mediaState(requestedRoot)
        .then((state) => {
          if (stale()) return;
          const was = resuming;
          const going = state.generating;
          resuming = going !== null;
          if (going !== null) {
            setRun((current) => (current.state === "generating" ? current : { state: "resumed", kind: going }));
            poll = setTimeout(look, RESUMED_POLL_MS);
          } else {
            setRun((current) => (current.state === "resumed" ? { state: "idle" } : current));
            if (was) reread();
          }
        })
        .catch(() => {
          if (!stale() && resuming) poll = setTimeout(look, RESUMED_POLL_MS);
        });
    }

    look();
    return () => {
      cancelled = true;
      clearTimeout(poll);
    };
  }, [supported, provider, requestedRoot]);

  async function generate(kind: MediaKind) {
    if (blocked || provider === null || busy) return;
    runsStarted.current += 1;
    setRun({ state: "generating", kind });
    try {
      await MEDIA[kind].generate(requestedRoot);
      setRun({ state: "idle" });
      reread();
    } catch (failure) {
      setRun({ state: "failed", message: errorMessage(failure), notSynced: isCommandError(failure, "not_synced") });
    }
  }

  /** Shows what `open` reads, titled `title` until it is read; a reply to an earlier opening is dropped. */
  async function openView(title: string, open: () => ReturnType<typeof openFile>) {
    const id = ++lastOpen.current;
    setOpened({ state: "loading", title, cited: null });
    try {
      const view = await open();
      if (id === lastOpen.current) setOpened({ state: "shown", view, cited: null });
    } catch (failure) {
      if (id === lastOpen.current) setOpened({ state: "failed", title, message: errorMessage(failure) });
    }
  }

  function openItem(item: FeedItem) {
    if (isMedia(item.kind)) {
      setPlaying({ ...item, kind: item.kind });
    } else if (item.kind === "report") {
      void openView(item.path, () => openCreated(requestedRoot, "report", item.path));
    } else if (item.kind === "summary") {
      if (item.chat !== null) onOpenChat(item.chat);
      else void openView(item.path, () => openCreated(requestedRoot, "summary", item.path));
    } else {
      void openView(item.path, () => openFile(requestedRoot, item.path));
    }
  }

  async function confirmDelete(item: FeedItem) {
    setDeletingBusy(true);
    setDeleteFailure(null);
    try {
      await deleteFeedItem(requestedRoot, item.kind, item.path);
      onDeleted?.(item);
    } catch (failure) {
      setDeleteFailure(errorMessage(failure));
    } finally {
      setDeletingBusy(false);
      setDeleting(null);
      reread();
    }
  }

  const now = new Date();
  const moments = items.map((item) => momentOf(item.at, now));
  const groups = [
    { title: "Сегодня", cards: items.filter((_, index) => moments[index].today) },
    { title: "Раньше", cards: items.filter((_, index) => !moments[index].today) },
  ].filter((group) => group.cards.length > 0);
  const momentLabel = (item: FeedItem) => moments[items.indexOf(item)].label;
  const quiet = items.length === 0 && loadFailure === null && running === null && !busy;

  return (
    <section aria-label="Лента" className="feed">
      <div className="feed-actions">
        <div ref={actionsSlot} className="feed-actions-slot" />
        {supported &&
          (Object.keys(MEDIA) as MediaKind[]).map((kind) => (
            <button
              key={kind}
              type="button"
              className="chat-prepared-button"
              title={MEDIA[kind].full}
              aria-label={MEDIA[kind].full}
              onClick={() => void generate(kind)}
              disabled={busy || blocked || requestedRoot === ""}
            >
              {MEDIA[kind].short}
            </button>
          ))}
      </div>
      <div className="feed-body">
        {running !== null && (
          <p role="status" className="feed-running">
            {running}
          </p>
        )}
        {run.state === "generating" && (
          <p role="status" className="feed-running">
            {MEDIA[run.kind].running} — {MEDIA[run.kind].usually} · {formatElapsed(elapsed)}
          </p>
        )}
        {run.state === "resumed" && (
          <p role="status" className="feed-running">
            {MEDIA[run.kind].running}…
          </p>
        )}
        {run.state === "failed" &&
          (run.notSynced ? (
            <p role="status" className="chat-hint">
              {run.message}
            </p>
          ) : (
            <p role="alert" className="error">
              {run.message}
            </p>
          ))}
        {loadFailure !== null && (
          <p role="alert" className="error">
            {loadFailure}
          </p>
        )}
        {deleteFailure !== null && (
          <p role="alert" className="error">
            {deleteFailure}
          </p>
        )}
        {quiet && <p className="feed-empty">Здесь появится всё, что вы создадите: сводки, сверки, документы, инфографика, подкасты и видео.</p>}
        {groups.map((group) => (
          <section key={group.title} role="group" aria-label={group.title} className="feed-day">
            <h3 className="feed-day-title">{group.title}</h3>
            <ul className="feed-list">
              {group.cards.map((item) => {
                const name = isMedia(item.kind) ? null : lastSegment(item.path);
                return (
                  <li key={`${item.kind}:${item.path}`} className="feed-card">
                    <button
                      type="button"
                      className="feed-card-open"
                      aria-label={`Открыть: ${KIND_NAMES[item.kind]}${name === null ? "" : ` ${name}`}`}
                      onClick={() => openItem(item)}
                    >
                      <span className={`feed-icon feed-icon--${item.kind}`}>
                        <FeedIcon kind={item.kind} />
                      </span>
                      <span className="feed-card-text">
                        <span className="feed-card-kind">{KIND_NAMES[item.kind]}</span>
                        {name !== null && (
                          <span className="feed-card-name" title={item.path}>
                            {name}
                          </span>
                        )}
                      </span>
                      <time className="feed-card-time" dateTime={item.at}>
                        {momentLabel(item)}
                      </time>
                    </button>
                    {item.deletable && (
                      <button type="button" className="icon-button feed-card-delete" aria-label="Удалить" title="Удалить" onClick={() => setDeleting(item)}>
                        <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
                          <path d="M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13M10 11v6M14 11v6" />
                        </svg>
                      </button>
                    )}
                  </li>
                );
              })}
            </ul>
          </section>
        ))}
      </div>
      {deleting && (
        <ConfirmDialog
          message={deleteWarning(deleting)}
          confirmLabel="Удалить"
          busy={deletingBusy}
          onConfirm={() => void confirmDelete(deleting)}
          onCancel={() => setDeleting(null)}
        />
      )}
      {playing && <MediaViewer item={playing} onClose={() => setPlaying(null)} />}
      {opened && (
        <DocumentModal
          opened={opened}
          onClose={() => {
            lastOpen.current++;
            setOpened(null);
          }}
        />
      )}
    </section>
  );
}
