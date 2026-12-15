import { KeyboardEvent, MouseEvent, useEffect, useId, useMemo, useRef, useState } from "react";

import {
  CreationStage,
  cancelCreation,
  FeedFolder,
  FeedItem,
  FeedKind,
  MediaKind,
  Provider,
  deleteFeedItem,
  errorMessage,
  feedFolder,
  generateInfographic,
  generatePodcast,
  generateVideo,
  isCommandError,
  mediaGenerating,
  mediaSupported,
  projectFeed,
  renameFeedItem,
} from "./api";
import { ActionIcon, ActionKind, ActionTile } from "./ActionTile";
import { ConfirmDialog } from "./ConfirmDialog";
import { CardMenu, FolderPeek, Spot } from "./FeedCardMenu";
import { CreatingCard } from "./CreatingCard";
import { formatSize } from "./fileSize";
import { ActionSet, CANCELLED_TEXT, Creating, FeedAction, NO_ACTIONS, NOTICE_MS, StopNotice } from "./feedActions";
import { ImageModal } from "./ImageModal";
import { FailureVerdict, feedVerdict } from "./media";
import { RenameDialog } from "./RenameDialog";
import { ReportDiffView, ReportVerdict } from "./ReportDiffView";
import { SummaryDrawer, SummaryVerdict } from "./SummaryDrawer";
import { VideoPlayer } from "./VideoPlayer";

/**
 * A media run and the stage the app tells for it. `resumed`: a generation this window did not start (it was reloaded
 * meanwhile), so its start time is unknown.
 */
type Run =
  | { state: "idle" }
  | { state: "generating"; root: string; kind: MediaKind; stage: CreationStage; startedAt: number }
  | { state: "resumed"; root: string; kind: MediaKind; stage: CreationStage }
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

/** The kind as «Переименовать <kind>» names it. */
const KIND_TO_RENAME: Record<FeedKind, string> = {
  infographic: "инфографику",
  podcast: "подкаст",
  video: "видео",
  report: "сверку",
  summary: "сводку",
  document: "документ",
};

const NO_ITEMS: FeedItem[] = [];
const NO_PATHS: string[] = [];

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

/** A card's popup: which card, the card's open button to give the focus back to, and where the popup lies. */
type CardPopup = { item: FeedItem; card: HTMLElement; spot: Spot };

/** A folder shown by its card; `shown` is null until it is read. */
type FolderPopup = CardPopup & { shown: FeedFolder | null };

const DOCUMENT_NOTE = "Документ — часть проекта: Claude Code и git увидят удаление.";
const KEYBOARD_MENU_INDENT = 16;

function deleteTitle(item: FeedItem): string {
  return `Удалить «${lastSegment(item.path)}»?`;
}

function deleteMessage(item: FeedItem): string {
  const size = item.size === undefined ? "" : ` (${formatSize(item.size)})`;
  return `Файл ${item.path}${size} удалится с диска. Отменить нельзя.`;
}

/** Under the card, a little in from its left: where a popup opened from the keyboard or by the card lies. */
function underCard(card: HTMLElement): Spot {
  const rect = card.getBoundingClientRect();
  return { x: rect.left + KEYBOARD_MENU_INDENT, y: rect.bottom + 4 };
}

const opensMenu = (event: KeyboardEvent) => (event.key === "F10" && event.shiftKey) || event.key === "ContextMenu";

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
  onDiscuss,
  onShowFile,
  onDeleted,
  onRenamed,
  unsavedDocuments = NO_PATHS,
  onOpenDocument,
  onOpenPodcast,
  playingPodcast = null,
}: {
  root: string;
  provider: Provider | null;
  blocked?: boolean;
  refresh?: number;
  chatActions?: ActionSet;
  onMediaActions?: (set: ActionSet) => void;
  /** Opens a summary's chat with that summary's reply brought to view; `summary` is the summary's file. */
  onOpenChat: (chat: string, summary: string) => void;
  /** Puts a finding of the comparison, quoted, into the open chat's question, unsent. */
  onDiscuss?: (text: string) => void;
  onShowFile?: (path: string) => void;
  /** Hears of each thing deleted, so a chat holding a deleted summary can be read again. */
  onDeleted?: (item: FeedItem) => void;
  /** Hears of each thing renamed with its new path, so a tab, the player or a chat holding the old one follows. */
  onRenamed?: (item: FeedItem, path: string) => void;
  /** Documents open with an edit not saved yet: they are not renamed until it is saved. */
  unsavedDocuments?: readonly string[];
  /** Opens a document as a tab beside the chat; the window keeps the tabs. */
  onOpenDocument?: (path: string) => void;
  /** Opens a podcast in the window's player, which lives outside the feed so the sound outlasts it. */
  onOpenPodcast?: (podcast: { path: string; when: string }) => void;
  /** The podcast playing now in the window, marked on its card. */
  playingPodcast?: string | null;
}) {
  const supported = useMediaSupported(provider);
  const [run, setRun] = useState<Run>({ state: "idle" });
  /** The media run the person stopped, handed to the window for `NOTICE_MS`. */
  const [notice, setNotice] = useState<StopNotice | null>(null);
  const [items, setItems] = useState<FeedItem[]>(NO_ITEMS);
  const [loadFailure, setLoadFailure] = useState<string | null>(null);
  const [rereads, setRereads] = useState(0);
  const [deleting, setDeleting] = useState<FeedItem | null>(null);
  const [deletingBusy, setDeletingBusy] = useState(false);
  const [deleteFailure, setDeleteFailure] = useState<string | null>(null);
  const [renaming, setRenaming] = useState<FeedItem | null>(null);
  const [renamingBusy, setRenamingBusy] = useState(false);
  const [renameFailure, setRenameFailure] = useState<string | null>(null);
  const [menu, setMenu] = useState<CardPopup | null>(null);
  const [folder, setFolder] = useState<FolderPopup | null>(null);
  const [folderFailure, setFolderFailure] = useState<string | null>(null);
  const folderRequests = useRef(0);
  const [playing, setPlaying] = useState<(FeedItem & { kind: MediaKind }) | null>(null);
  const [reading, setReading] = useState<FeedItem | null>(null);
  /** Like `failedAt`, for the summary whose file the panel could not read. */
  const [readingFailedAt, setReadingFailedAt] = useState<number | null>(null);
  const [comparing, setComparing] = useState<FeedItem | null>(null);
  /** Like `failedAt`, for the report the comparison could not read. */
  const [comparingFailedAt, setComparingFailedAt] = useState<number | null>(null);
  /**
   * Feed reads that came back, answered or refused; a failed video or summary waits for the first one after its failure
   * to learn if its file is gone. A refused read leaves the last items, so the file counts as still there.
   */
  const [feedReads, setFeedReads] = useState(0);
  const [failedAt, setFailedAt] = useState<number | null>(null);
  const runsStarted = useRef(0);
  const requestedRoot = root.trim();
  const busy = run.state === "generating" || run.state === "resumed";
  const ownRun = run.state === "generating" ? run.startedAt : null;
  const reread = () => setRereads((count) => count + 1);

  useEffect(() => {
    setItems(NO_ITEMS);
    setLoadFailure(null);
    setDeleteFailure(null);
    setNotice(null);
    setRenaming(null);
    setMenu(null);
    folderRequests.current += 1;
    setFolder(null);
    setFolderFailure(null);
    setReading(null);
    setReadingFailedAt(null);
    setComparing(null);
    setComparingFailedAt(null);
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
              current.state === "generating"
                ? current
                : { state: "resumed", root: requestedRoot, kind: going.kind, stage: going.stage },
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

  useEffect(() => {
    if (notice === null) return;
    const shown = setTimeout(() => setNotice(null), NOTICE_MS);
    return () => clearTimeout(shown);
  }, [notice]);

  async function generate(kind: MediaKind) {
    if (blocked || provider === null || busy) return;
    runsStarted.current += 1;
    setNotice(null);
    setRun({ state: "generating", root: requestedRoot, kind, stage: "sending", startedAt: Date.now() });
    try {
      await MEDIA[kind].generate(requestedRoot);
      setRun({ state: "idle" });
      reread();
    } catch (failure) {
      if (isCommandError(failure, "cancelled")) {
        setRun({ state: "idle" });
        setNotice(stoppedMedia(kind, errorMessage(failure)));
        reread();
        return;
      }
      setRun({ state: "failed", message: errorMessage(failure), notSynced: isCommandError(failure, "not_synced") });
    }
  }

  /**
   * Stops the media run. The window's own run hears how it ended from its generation; one picked up after a reload
   * is only told stopped, and the feed reads itself again when the app tells it ended.
   */
  function stopMedia() {
    if (run.state !== "generating" && run.state !== "resumed") return;
    const resumed = run.state === "resumed";
    const { kind } = run;
    cancelCreation(run.root, "media")
      .then(() => {
        if (resumed) setNotice(stoppedMedia(kind, CANCELLED_TEXT));
      })
      .catch(() => {});
  }

  /** What the window tells of a stopped media run; starting again clears it. */
  function stoppedMedia(kind: MediaKind, told: string): StopNotice {
    return {
      kind: MEDIA[kind].action,
      told,
      at: Date.now(),
      again: () => {
        setNotice(null);
        void startMedia.current(kind);
      },
    };
  }

  function openItem(item: FeedItem) {
    if (item.kind === "podcast") {
      onOpenPodcast?.({ path: item.path, when: whenOf(item.at, new Date()) });
    } else if (isMedia(item.kind)) {
      setFailedAt(null);
      setPlaying({ ...item, kind: item.kind });
    } else if (item.kind === "report") {
      setComparingFailedAt(null);
      setComparing(item);
    } else if (item.kind === "summary") {
      setReadingFailedAt(null);
      setReading(item);
    } else {
      onOpenDocument?.(item.path);
    }
  }

  /** A right click opens the menu at the pointer; a click the keyboard made (at 0, 0) opens it under the card. */
  function openMenuAtPointer(item: FeedItem, event: MouseEvent<HTMLElement>) {
    event.preventDefault();
    const card = event.currentTarget;
    const byKeyboard = event.clientX === 0 && event.clientY === 0;
    setMenu({ item, card, spot: byKeyboard ? underCard(card) : { x: event.clientX, y: event.clientY } });
  }

  function openMenuFromKeyboard(item: FeedItem, event: KeyboardEvent<HTMLElement>) {
    if (!opensMenu(event)) return;
    event.preventDefault();
    setMenu({ item, card: event.currentTarget, spot: underCard(event.currentTarget) });
  }

  function closeMenu(back: boolean) {
    if (back) menu?.card.focus();
    setMenu(null);
  }

  /** Reads the folder; an answer comes too late once the folder is closed, another opened or the project changed. */
  function showFolder({ item, card }: CardPopup) {
    const request = ++folderRequests.current;
    const current = () => folderRequests.current === request;
    setFolderFailure(null);
    setFolder({ item, card, spot: underCard(card), shown: null });
    feedFolder(requestedRoot, item.kind, item.path)
      .then((shown) => {
        if (current()) setFolder((open) => (open === null ? open : { ...open, shown }));
      })
      .catch((failure) => {
        if (!current()) return;
        setFolder(null);
        setFolderFailure(errorMessage(failure));
      });
  }

  function closeFolder(back: boolean) {
    folderRequests.current += 1;
    if (back) folder?.card.focus();
    setFolder(null);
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

  function startRenaming(item: FeedItem) {
    setRenameFailure(null);
    setRenaming(item);
  }

  /**
   * A refused name keeps the dialog open with the reason; a renamed one closes it, the summary, comparison or media open
   * on it follow its new path, and the feed reads itself again.
   */
  async function confirmRename(item: FeedItem, name: string) {
    setRenamingBusy(true);
    setRenameFailure(null);
    try {
      const path = await renameFeedItem(requestedRoot, item.kind, item.path, name);
      const follow = <T extends FeedItem>(open: T | null): T | null =>
        open !== null && open.kind === item.kind && open.path === item.path ? { ...open, path } : open;
      setReading(follow);
      setComparing(follow);
      setPlaying(follow);
      setRenaming(null);
      onRenamed?.(item, path);
      reread();
    } catch (failure) {
      setRenameFailure(errorMessage(failure));
    } finally {
      setRenamingBusy(false);
    }
  }

  const stopMediaNow = useRef(stopMedia);
  stopMediaNow.current = stopMedia;
  const mediaCreating = useMemo(
    (): Creating | null =>
      run.state === "generating" || run.state === "resumed"
        ? {
            kind: MEDIA[run.kind].action,
            stage: run.stage,
            startedAt: run.state === "generating" ? run.startedAt : null,
            stop: () => stopMediaNow.current(),
          }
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
      notice,
    }),
    [supported, mediaHeld, mediaCreating, notice],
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
      : feedVerdict(items, playing.kind, playing.path);
  /** The summary read as the feed lists it now, so its chat follows a deletion; the copy clicked once it is gone. */
  const readingNow = reading === null ? null : (items.find((item) => item.kind === "summary" && item.path === reading.path) ?? null);
  const readingVerdict: SummaryVerdict | undefined =
    reading === null || readingFailedAt === null || feedReads <= readingFailedAt
      ? undefined
      : readingNow !== null
        ? "listed"
        : "missing";
  const comparingVerdict: ReportVerdict | undefined =
    comparing === null || comparingFailedAt === null || feedReads <= comparingFailedAt
      ? undefined
      : items.some((item) => item.kind === "report" && item.path === comparing.path)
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
        {folderFailure !== null && (
          <p role="alert" className="error">
            {folderFailure}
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
                  const name = lastSegment(item.path);
                  return (
                    <li key={`${item.kind}:${item.path}`} className="feed-card">
                      <button
                        type="button"
                        className="feed-card-open"
                        aria-label={`Открыть: ${KIND_NAMES[item.kind]} ${name}`}
                        aria-haspopup="menu"
                        onClick={() => openItem(item)}
                        onContextMenu={(event) => openMenuAtPointer(item, event)}
                        onKeyDown={(event) => openMenuFromKeyboard(item, event)}
                      >
                        <span className={`feed-icon feed-icon--${item.kind}`}>
                          <FeedIcon kind={item.kind} />
                        </span>
                        <span className="feed-card-text">
                          <span className="feed-card-kind">{KIND_NAMES[item.kind]}</span>
                          <span className="feed-card-name" title={item.path}>
                            {name}
                          </span>
                        </span>
                        <span className="feed-card-meta">
                          <time className="feed-card-time" dateTime={item.at}>
                            {momentLabel(item)}
                          </time>
                          {item.kind === "podcast" && item.path === playingPodcast && <span className="feed-card-playing">▮▮ играет</span>}
                        </span>
                      </button>
                    </li>
                  );
                })}
              </ul>
            )}
          </section>
        ))}
      </div>
      {menu && (
        <CardMenu
          key={`${menu.item.kind}:${menu.item.path}`}
          spot={menu.spot}
          deletable={menu.item.deletable}
          onShowFolder={() => showFolder(menu)}
          onRename={() => startRenaming(menu.item)}
          onDelete={() => setDeleting(menu.item)}
          onClose={closeMenu}
        />
      )}
      {folder && (
        <FolderPeek
          key={`${folder.item.kind}:${folder.item.path}`}
          spot={folder.spot}
          current={lastSegment(folder.item.path)}
          folder={folder.shown}
          onClose={closeFolder}
        />
      )}
      {deleting && (
        <ConfirmDialog
          title={deleteTitle(deleting)}
          message={deleteMessage(deleting)}
          note={deleting.kind === "document" ? DOCUMENT_NOTE : undefined}
          confirmLabel="Удалить"
          busy={deletingBusy}
          onConfirm={() => void confirmDelete(deleting)}
          onCancel={() => setDeleting(null)}
        />
      )}
      {renaming && (
        <RenameDialog
          key={`${renaming.kind}:${renaming.path}`}
          kindName={KIND_TO_RENAME[renaming.kind]}
          path={renaming.path}
          unsaved={renaming.kind === "document" && unsavedDocuments.includes(renaming.path)}
          busy={renamingBusy}
          failure={renameFailure}
          onRename={(name) => void confirmRename(renaming, name)}
          onEdit={() => setRenameFailure(null)}
          onCancel={() => setRenaming(null)}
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
      {comparing && (
        <ReportDiffView
          root={requestedRoot}
          path={comparing.path}
          when={whenOf(comparing.at, now)}
          onClose={() => setComparing(null)}
          onDiscuss={(text) => {
            setComparing(null);
            onDiscuss?.(text);
          }}
          onFailed={() => {
            setComparingFailedAt(feedReads);
            reread();
          }}
          verdict={comparingVerdict}
        />
      )}
    </section>
  );
}
