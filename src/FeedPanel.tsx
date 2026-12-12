import { convertFileSrc } from "@tauri-apps/api/core";
import { useEffect, useId, useMemo, useRef, useState } from "react";

import {
  CreationStage,
  FeedItem,
  FeedKind,
  MediaKind,
  Provider,
  deleteFeedItem,
  errorMessage,
  generateInfographic,
  generatePodcast,
  generateVideo,
  isCommandError,
  mediaGenerating,
  mediaSupported,
  openCreated,
  openFile,
  projectFeed,
} from "./api";
import { ActionIcon, ActionKind, ActionTile } from "./ActionTile";
import { ConfirmDialog } from "./ConfirmDialog";
import { CreatingCard } from "./CreatingCard";
import { DocumentModal, Opened } from "./DocumentModal";
import { ActionSet, Creating, FeedAction, NO_ACTIONS } from "./feedActions";
import { ImageModal } from "./ImageModal";
import { SummaryDrawer, SummaryVerdict } from "./SummaryDrawer";
import { FailureVerdict, VideoPlayer } from "./VideoPlayer";

/**
 * A media run and the stage the app tells for it. `resumed`: a generation this window did not start (it was reloaded
 * meanwhile), so its start time is unknown.
 */
type Run =
  | { state: "idle" }
  | { state: "generating"; kind: MediaKind; stage: CreationStage; startedAt: number }
  | { state: "resumed"; kind: MediaKind; stage: CreationStage }
  | { state: "failed"; message: string; notSynced: boolean };

type KindInfo = {
  action: ActionKind;
  short: string;
  full: string;
  generate: (root: string) => Promise<unknown>;
};

const NO_MEDIA_TEXT = "Этот провайдер не создаёт медиа.";
const RESUMED_POLL_MS = 3000;
const STAGE_POLL_MS = 1000;
const RFC3339_MOMENT = /^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2})/;

const MEDIA: Record<MediaKind, KindInfo> = {
  infographic: {
    action: "info",
    short: "Инфо",
    full: "Инфографика",
    generate: generateInfographic,
  },
  podcast: {
    action: "pod",
    short: "Подкаст",
    full: "Подкаст",
    generate: generatePodcast,
  },
  video: {
    action: "vid",
    short: "Видео",
    full: "Видео",
    generate: generateVideo,
  },
};

const KIND_NAMES: Record<FeedKind, string> = {
  infographic: "Инфографика",
  podcast: "Подкаст",
  video: "Видео",
  report: "Сверка",
  summary: "Сводка",
  document: "Документ",
};

const KIND_ACTIONS: Record<FeedKind, ActionKind> = {
  infographic: "info",
  podcast: "pod",
  video: "vid",
  report: "report",
  summary: "sum",
  document: "doc",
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

/** «сегодня 10:41» or «08.12 10:41»: the moment a viewer names in its title. */
function whenOf(at: string, now: Date): string {
  const moment = momentOf(at, now);
  return moment.today ? `сегодня ${moment.label}` : moment.label;
}

/** Asked again on every provider switch; unknown counts as unsupported, so the media buttons stay hidden. */
function useMediaSupported(provider: Provider | null): boolean {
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
  return <ActionIcon kind={KIND_ACTIONS[kind]} />;
}

/** A podcast over the window through the asset protocol, with the native controls; Esc, the button and the backdrop close it. */
function PodcastViewer({ item, onClose }: { item: FeedItem; onClose: () => void }) {
  const closeButton = useRef<HTMLButtonElement>(null);
  const onCloseRef = useRef(onClose);
  onCloseRef.current = onClose;
  const title = KIND_NAMES.podcast;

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
        <audio controls preload="metadata" src={convertFileSrc(item.path)} aria-label={title} />
      </div>
    </div>
  );
}

/** An action of the row as a tile; its hints stay on the page, visually hidden, as the tile's description. */
function RowAction({ action }: { action: FeedAction }) {
  const id = useId();
  const hintIds = action.hints.map((_, index) => `${id}-hint-${index}`);
  return (
    <>
      <ActionTile
        kind={action.kind}
        caption={action.caption}
        label={action.label}
        hints={action.hints}
        describedBy={hintIds.length === 0 ? undefined : hintIds.join(" ")}
        disabled={action.disabled}
        onClick={action.run}
      />
      {action.hints.map((hint, index) => (
        <p key={hint} id={hintIds[index]} className="hint visually-hidden">
          {hint}
        </p>
      ))}
    </>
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
 * from disk on every show. `chatActions` are the chat's actions, drawn first in the row, and what the chat is creating
 * now, shown first with the media run; `refresh` counts the window's requests to read the feed again.
 * One media run goes at a time whatever its kind; `blocked` holds it while the provider choice is still being saved.
 * `onMediaActions` hears the media actions with the media run, so the window can start them with the feed folded;
 * they are told even when the provider makes no media, held then, though the row does not draw them.
 */
export function FeedPanel({
  root,
  provider,
  blocked = false,
  refresh = 0,
  chatActions = NO_ACTIONS,
  onMediaActions,
  onOpenChat,
  onShowFile,
  onDeleted,
  onOpenDocument,
}: {
  root: string;
  provider: Provider | null;
  blocked?: boolean;
  refresh?: number;
  chatActions?: ActionSet;
  onMediaActions?: (set: ActionSet) => void;
  /** Opens a summary's chat with that summary's reply brought to view; `summary` is the summary's file. */
  onOpenChat: (chat: string, summary: string) => void;
  onShowFile?: (path: string) => void;
  /** Hears of each thing deleted, so a chat holding a deleted summary can be read again. */
  onDeleted?: (item: FeedItem) => void;
  /** Opens a document as a tab beside the chat; the window keeps the tabs. */
  onOpenDocument?: (path: string) => void;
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
  const [reading, setReading] = useState<FeedItem | null>(null);
  /** Like `failedAt`, for the summary whose file the panel could not read. */
  const [readingFailedAt, setReadingFailedAt] = useState<number | null>(null);
  /**
   * Feed reads that came back, answered or refused; a failed video or summary waits for the first one after its failure
   * to learn if its file is gone. A refused read leaves the last items, so the file counts as still there.
   */
  const [feedReads, setFeedReads] = useState(0);
  const [failedAt, setFailedAt] = useState<number | null>(null);
  const lastOpen = useRef(0);
  const runsStarted = useRef(0);
  const requestedRoot = root.trim();
  const busy = run.state === "generating" || run.state === "resumed";
  const ownRun = run.state === "generating" ? run.startedAt : null;
  const reread = () => setRereads((count) => count + 1);

  useEffect(() => {
    setItems(NO_ITEMS);
    setLoadFailure(null);
    setDeleteFailure(null);
    setReading(null);
    setReadingFailedAt(null);
  }, [requestedRoot, provider]);

  useEffect(() => {
    if (requestedRoot === "") return;
    let cancelled = false;
    projectFeed(requestedRoot)
      .then((found) => {
        if (cancelled) return;
        setItems(found);
        setLoadFailure(null);
        setFeedReads((count) => count + 1);
      })
      .catch((failure) => {
        if (cancelled) return;
        setLoadFailure(errorMessage(failure));
        setFeedReads((count) => count + 1);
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
      mediaGenerating(requestedRoot)
        .then((going) => {
          if (stale()) return;
          const was = resuming;
          resuming = going !== null;
          if (going !== null) {
            setRun((current) =>
              current.state === "generating" ? current : { state: "resumed", kind: going.kind, stage: going.stage },
            );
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

  /** The stage of the window's own generation, asked each second while it runs; until told, it is the first. */
  useEffect(() => {
    if (ownRun === null || requestedRoot === "") return;
    let stopped = false;
    let poll: ReturnType<typeof setTimeout> | undefined;
    function look() {
      mediaGenerating(requestedRoot)
        .then((going) => {
          if (stopped || going === null) return;
          setRun((current) =>
            current.state === "generating" && current.startedAt === ownRun && current.kind === going.kind && current.stage !== going.stage
              ? { ...current, stage: going.stage }
              : current,
          );
        })
        .catch(() => {})
        .finally(() => {
          if (!stopped) poll = setTimeout(look, STAGE_POLL_MS);
        });
    }
    look();
    return () => {
      stopped = true;
      clearTimeout(poll);
    };
  }, [ownRun, requestedRoot]);

  async function generate(kind: MediaKind) {
    if (blocked || provider === null || busy) return;
    runsStarted.current += 1;
    setRun({ state: "generating", kind, stage: "sending", startedAt: Date.now() });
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
      setFailedAt(null);
      setPlaying({ ...item, kind: item.kind });
    } else if (item.kind === "report") {
      void openView(item.path, () => openCreated(requestedRoot, "report", item.path));
    } else if (item.kind === "summary") {
      setReadingFailedAt(null);
      setReading(item);
    } else {
      onOpenDocument?.(item.path);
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

  const mediaCreating = useMemo(
    (): Creating | null =>
      run.state === "generating" || run.state === "resumed"
        ? { kind: MEDIA[run.kind].action, stage: run.stage, startedAt: run.state === "generating" ? run.startedAt : null }
        : null,
    [run],
  );
  /** Media actions start through this, so a `run` the window keeps always reaches the panel as it is now. */
  const startMedia = useRef(generate);
  startMedia.current = generate;
  const mediaHeld = !supported || busy || blocked || requestedRoot === "";
  const mediaSet = useMemo(
    (): ActionSet => ({
      actions: (Object.keys(MEDIA) as MediaKind[]).map((kind) => ({
        kind: MEDIA[kind].action,
        caption: MEDIA[kind].short,
        label: MEDIA[kind].full,
        hints: supported ? [] : [NO_MEDIA_TEXT],
        disabled: mediaHeld,
        run: () => void startMedia.current(kind),
      })),
      creating: mediaCreating,
    }),
    [supported, mediaHeld, mediaCreating],
  );
  const reportMedia = useRef(onMediaActions);
  reportMedia.current = onMediaActions;
  useEffect(() => {
    reportMedia.current?.(mediaSet);
  }, [mediaSet]);
  useEffect(() => () => reportMedia.current?.(NO_ACTIONS), []);
  const creatings = [chatActions.creating, mediaCreating].filter((creating): creating is Creating => creating !== null);
  const now = new Date();
  const moments = items.map((item) => momentOf(item.at, now));
  const groups = [
    { title: "Сегодня", cards: items.filter((_, index) => moments[index].today), creatings },
    { title: "Раньше", cards: items.filter((_, index) => !moments[index].today), creatings: [] },
  ].filter((group) => group.cards.length > 0 || group.creatings.length > 0);
  const momentLabel = (item: FeedItem) => moments[items.indexOf(item)].label;
  const playingWhen = playing === null ? "" : whenOf(playing.at, now);
  /** The shown media file could not be read: the feed reads again to tell whether it is gone. */
  const playingFailed = () => {
    setFailedAt(feedReads);
    reread();
  };
  /** The project's infographics, oldest first: the versions the infographic viewer numbers. */
  const infographics = items.filter((item) => item.kind === "infographic").sort((a, b) => Date.parse(a.at) - Date.parse(b.at));
  const playingVerdict: FailureVerdict | undefined =
    playing === null || failedAt === null || feedReads <= failedAt
      ? undefined
      : items.some((item) => item.kind === playing.kind && item.path === playing.path)
        ? "unplayable"
        : "missing";
  /** The summary read as the feed lists it now, so its chat follows a deletion; the copy clicked once it is gone. */
  const readingNow = reading === null ? null : (items.find((item) => item.kind === "summary" && item.path === reading.path) ?? null);
  const readingVerdict: SummaryVerdict | undefined =
    reading === null || readingFailedAt === null || feedReads <= readingFailedAt
      ? undefined
      : readingNow !== null
        ? "listed"
        : "missing";
  const quiet = items.length === 0 && loadFailure === null && creatings.length === 0;
  const mediaActions: FeedAction[] = supported ? mediaSet.actions : [];

  return (
    <section aria-label="Лента" className="feed">
      <div className="feed-actions">
        {[...chatActions.actions, ...mediaActions].map((action) => (
          <RowAction key={action.kind} action={action} />
        ))}
      </div>
      <div className="feed-body">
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
        {quiet && <p className="feed-empty">Здесь появится всё, что вы создадите.</p>}
        {groups.map((group) => (
          <section key={group.title} role="group" aria-label={group.title} className="feed-day">
            <h3 className="feed-day-title">{group.title}</h3>
            {group.creatings.map((creating) => (
              <CreatingCard key={creating.kind} creating={creating} />
            ))}
            {group.cards.length > 0 && (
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
            )}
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
      {playing?.kind === "infographic" && (
        <ImageModal
          versions={infographics.map((item) => ({ path: item.path, when: whenOf(item.at, now) }))}
          current={{ path: playing.path, when: playingWhen }}
          onSelect={(version) => {
            const item = infographics.find((one) => one.path === version.path);
            if (item !== undefined) openItem(item);
          }}
          onClose={() => setPlaying(null)}
          onFailed={playingFailed}
          verdict={playingVerdict}
        />
      )}
      {playing?.kind === "podcast" && <PodcastViewer item={playing} onClose={() => setPlaying(null)} />}
      {playing?.kind === "video" && (
        <VideoPlayer
          path={playing.path}
          when={playingWhen}
          verdict={playingVerdict}
          onClose={() => setPlaying(null)}
          onFailed={playingFailed}
        />
      )}
      {reading && (
        <SummaryDrawer
          root={requestedRoot}
          path={reading.path}
          when={whenOf(reading.at, now)}
          chat={(readingNow ?? reading).chat}
          onClose={() => setReading(null)}
          onOpenChat={(chat) => {
            setReading(null);
            onOpenChat(chat, reading.path);
          }}
          onShowFile={() => onShowFile?.(reading.path)}
          onFailed={() => {
            setReadingFailedAt(feedReads);
            reread();
          }}
          verdict={readingVerdict}
        />
      )}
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
