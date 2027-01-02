import { Dispatch, MutableRefObject, SetStateAction, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { flushSync } from "react-dom";

import {
  Accounts,
  AnswerSource,
  ChatEntry,
  CommandError,
  ConsentState,
  KnowledgeStatus as Status,
  Mode,
  Provider,
  Settings,
  accounts as readAccounts,
  createChat,
  defaultProjectRoot,
  errorMessage,
  isCommandError,
  getConsent,
  getEditModelConsent,
  getSettings,
  knowledgeStatus,
  listChats,
  openProject,
  openTestProject,
  pickFolder,
  providerOf,
  rememberProject,
  resetTestProject,
  runningOperation,
  saveSettings,
  setConsent,
  setEditModelConsent,
  startChatsOver,
} from "./api";
import { ChatList } from "./ChatList";
import { UnsavedContext, useClosing } from "./closing";
import { AttachRequest, ChatPanel, EditModelConsent, NotebookConsent } from "./ChatPanel";
import { ConsentPrompt } from "./ConsentPrompt";
import { DocumentTabsContext } from "./DocumentModal";
import { DocumentTab } from "./DocumentTab";
import { ActionSet, NO_ACTIONS, inRowOrder, latestNotice, stopNoticeText } from "./feedActions";
import { ConfirmDialog } from "./ConfirmDialog";
import { FeedPanel, SummaryRequest } from "./FeedPanel";
import { FeedRailActions } from "./FeedRail";
import { KnowledgeStatus, ShownStatus } from "./KnowledgeStatus";
import { PodcastPlayer } from "./PodcastPlayer";
import { LoginOutcome, Reopened, Startup, WithoutNotebook } from "./Startup";
import { FocusRequest, ProjectFiles } from "./ProjectFiles";
import { SettingsPopover, SettingsTab } from "./SettingsPopover";
import { useVisibleTheme } from "./theme";
import { usePodcast } from "./usePodcast";

const STATUS_POLL_MS = 1000;
const LEFT_OPEN_KEY = "livingdocs.left-open";
const RIGHT_OPEN_KEY = "livingdocs.right-open";
const OPEN_CHAT_KEY = "livingdocs.open-chat";
const NO_CHAT_TITLE = "Чат";

const ICONS = {
  collapseLeft: "M3 6a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2zM9 4v16M15 10l-2 2 2 2",
  expandLeft: "M3 6a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2zM9 4v16M13 10l2 2-2 2",
  collapseRight: "M3 6a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2zM15 4v16M9 10l2 2-2 2",
  expandRight: "M3 6a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2zM15 4v16M11 10l-2 2 2 2",
  chats: "M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z",
  files: "M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z",
  light: "M12 4V2M12 22v-2M4 12H2M22 12h-2M5.6 5.6 4.2 4.2M19.8 19.8l-1.4-1.4M5.6 18.4l-1.4 1.4M19.8 4.2l-1.4 1.4M12 8a4 4 0 1 0 0 8 4 4 0 0 0 0-8z",
  dark: "M21 12.8A9 9 0 1 1 11.2 3a7 7 0 0 0 9.8 9.8z",
  person: "M12 4a4 4 0 1 0 0 8 4 4 0 0 0 0-8zM4 21a8 8 0 0 1 16 0",
} as const;

function lastSegment(path: string): string {
  return path.split(/[\\/]/).filter(Boolean).pop() ?? path;
}

function Icon({ name, size = 18 }: { name: keyof typeof ICONS; size?: number }) {
  return (
    <svg aria-hidden="true" width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
      <path d={ICONS[name]} />
    </svg>
  );
}

function IconButton({ label, icon, onClick }: { label: string; icon: keyof typeof ICONS; onClick: () => void }) {
  return (
    <button type="button" className="icon-button" aria-label={label} title={label} onClick={onClick}>
      <Icon name={icon} />
    </button>
  );
}

/** A side panel's open state, kept in `localStorage`: it is the window's state, not the project's data. */
function useStoredOpen(key: string): [boolean, (open: boolean) => void] {
  const [open, setOpen] = useState(() => {
    try {
      return localStorage.getItem(key) !== "0";
    } catch {
      return true;
    }
  });
  const change = useCallback(
    (next: boolean) => {
      setOpen(next);
      try {
        localStorage.setItem(key, next ? "1" : "0");
      } catch {
        // A window without storage keeps the state for this run only.
      }
    },
    [key],
  );
  return [open, change];
}

/**
 * How much room the window has for its side panels: «Создать» folds below `MIDDLE_BELOW`, both sides below
 * `NARROW_BELOW`, so the chat keeps a readable width.
 */
type Room = "wide" | "middle" | "narrow";
const MIDDLE_BELOW = 1000;
const NARROW_BELOW = 760;
type Side = "left" | "right";

function roomOf(width: number): Room {
  if (width < NARROW_BELOW) return "narrow";
  return width < MIDDLE_BELOW ? "middle" : "wide";
}

function useRoom(): Room {
  const [room, setRoom] = useState(() => roomOf(window.innerWidth));
  useEffect(() => {
    const measure = () => setRoom(roomOf(window.innerWidth));
    window.addEventListener("resize", measure);
    return () => window.removeEventListener("resize", measure);
  }, []);
  return room;
}

type ConsentApi = {
  read: (root: string) => Promise<ConsentState>;
  write: (root: string, allowed: boolean, replaceDamaged: boolean) => Promise<ConsentState>;
};

const NOTEBOOK_CONSENT: ConsentApi = { read: getConsent, write: setConsent };
const EDIT_MODEL_CONSENT: ConsentApi = { read: getEditModelConsent, write: setEditModelConsent };

/**
 * One of the project's upload consents, asked only for the real provider: the fake one sends nothing anywhere.
 * `consent` is null until the answer for the open folder has come, so nothing is ever sent on another folder's
 * consent. Only the latest request may update the result; `change` tells whether the answer was kept. A consent over a
 * damaged settings file waits on `damaged` until the person answers `answerDamaged`: replace the file or leave it.
 */
function useConsent(root: string, provider: Provider | null, { read, write }: ConsentApi) {
  const [answer, setAnswer] = useState<{ root: string; state: ConsentState } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [damaged, setDamaged] = useState(false);
  const pending = useRef<((replace: boolean) => void) | null>(null);
  const latest = useRef(0);

  /** Settles a waiting question; a new question, another project or unmounting settle the old one as «leave it». */
  const answerDamaged = useCallback((replace: boolean) => {
    const resolve = pending.current;
    pending.current = null;
    setDamaged(false);
    resolve?.(replace);
  }, []);

  useEffect(() => () => answerDamaged(false), [root, answerDamaged]);
  const needed = provider === "notebooklm";

  useEffect(() => {
    const id = ++latest.current;
    setError(null);
    if (!needed || root === "") return;
    read(root)
      .then((state) => {
        if (id === latest.current) setAnswer({ root, state });
      })
      .catch(() => {
        if (id === latest.current) setAnswer(null);
      });
  }, [root, needed, read]);

  const change = useCallback(
    async (allowed: boolean): Promise<boolean> => {
      const id = ++latest.current;
      setError(null);
      setSaving(true);
      try {
        let state: ConsentState;
        try {
          state = await write(root, allowed, false);
        } catch (failure) {
          if (!isCommandError(failure, "settings_damaged")) throw failure;
          setSaving(false);
          const replace = await new Promise<boolean>((resolve) => {
            answerDamaged(false);
            pending.current = resolve;
            setDamaged(true);
          });
          if (!replace || id !== latest.current) return false;
          setSaving(true);
          state = await write(root, allowed, true);
        }
        if (id === latest.current) setAnswer({ root, state });
        return true;
      } catch (failure) {
        if (id === latest.current) setError(errorMessage(failure));
        return false;
      } finally {
        setSaving(false);
      }
    },
    [root, write, answerDamaged],
  );

  const consent = answer !== null && answer.root === root ? answer.state : null;
  return { needed, consent, error, saving, change, damaged, answerDamaged };
}

/**
 * The app's settings: applied only once the backend has kept them, so the window never shows a provider not in use.
 * Writes never overlap; `blocking` is a write of the provider or its path, which holds notebook actions meanwhile.
 */
function useSettings() {
  const [settings, setSettings] = useState<Settings | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [blocking, setBlocking] = useState(false);
  const savingNow = useRef(false);

  useEffect(() => {
    let cancelled = false;
    getSettings()
      .then((loaded) => {
        if (!cancelled) setSettings(loaded);
      })
      .catch((failure) => {
        if (!cancelled) setError(errorMessage(failure));
      });
    return () => {
      cancelled = true;
    };
  }, []);

  /** True once the backend has kept `next`; a write refused or not started (one runs already) is false. */
  async function save(next: Settings): Promise<boolean> {
    if (savingNow.current || settings === null) return false;
    const blocks = next.mode !== settings.mode || next.notebooklm_path !== settings.notebooklm_path;
    savingNow.current = true;
    setError(null);
    setSaving(true);
    setBlocking(blocks);
    try {
      await saveSettings(next);
      setSettings(next);
      return true;
    } catch (failure) {
      setError(errorMessage(failure));
      return false;
    } finally {
      savingNow.current = false;
      setSaving(false);
      setBlocking(false);
    }
  }

  return { settings, error, saving, blocking, save };
}

/**
 * The project the mode brings: the test mode opens the test project by itself (its failure kept for «Повторить»);
 * leaving it closes the project, or opens `nextRoot` when an own folder was picked to leave it for; the normal mode
 * starts with the folder opened last, else with the one the app runs from.
 */
function useTestProject(mode: Mode | null, setRoot: Dispatch<SetStateAction<string>>, nextRoot: MutableRefObject<string | null>) {
  const [failure, setFailure] = useState<string | null>(null);
  const [attempt, setAttempt] = useState(0);
  const shownMode = useRef<Mode | null>(null);

  useEffect(() => {
    if (mode === null) return;
    const before = shownMode.current;
    shownMode.current = mode;
    let cancelled = false;
    if (mode === "test") {
      setRoot("");
      setFailure(null);
      openTestProject()
        .then((found) => {
          if (!cancelled) setRoot(found);
        })
        .catch((error) => {
          if (!cancelled) setFailure(errorMessage(error));
        });
    } else if (before === "test") {
      setRoot(nextRoot.current ?? "");
      nextRoot.current = null;
    } else if (before === null) {
      defaultProjectRoot()
        .then((found) => {
          if (!cancelled && found) setRoot((current) => current || found);
        })
        .catch(() => {});
    }
    return () => {
      cancelled = true;
    };
  }, [mode, attempt, setRoot]);

  /**
   * Resets the test project, then opens it anew so its chats, files and knowledge are read again. The closing is
   * rendered at once: left to a timer, it may merge with the reopening into no change at all, and the window would
   * keep the chats and the feed of the project as it was before the reset. A reset that failed midway may have
   * changed the project all the same, so it is opened anew then too; one refused as busy changed nothing.
   */
  const reset = useCallback(async () => {
    const reopen = (found: string) => {
      flushSync(() => setRoot(""));
      setRoot(found);
    };
    try {
      reopen(await resetTestProject());
    } catch (error) {
      if (!isCommandError(error, "busy")) {
        const found = await openTestProject().catch(() => null);
        if (found) reopen(found);
      }
      throw error;
    }
  }, [setRoot]);

  return { failure, retry: () => setAttempt((count) => count + 1), reset };
}

/** What runs now in the app, asked every second while the settings are open, so the mode and the reset hold. */
function useRunningOperation(asking: boolean) {
  const [running, setRunning] = useState<string | null>(null);

  useEffect(() => {
    if (!asking) return;
    let cancelled = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const poll = () => {
      runningOperation()
        .then((now) => {
          if (!cancelled) setRunning(now);
        })
        .catch(() => {})
        .finally(() => {
          if (!cancelled) timer = setTimeout(poll, STATUS_POLL_MS);
        });
    };
    poll();
    return () => {
      cancelled = true;
      clearTimeout(timer);
    };
  }, [asking]);

  return asking ? running : null;
}

function asCommandError(failure: unknown): CommandError {
  if (typeof failure === "object" && failure !== null && "kind" in failure && "message" in failure) {
    return failure as CommandError;
  }
  return { kind: "internal", message: errorMessage(failure) };
}

/**
 * Opens the project in the app, which syncs it at once and after each quiet pause, then polls what the app knows of
 * its knowledge while it stays open. Opened again when the provider or the notebook consent changes.
 */
function useKnowledge(root: string, ready: boolean, provider: Provider | null, sendAllowed: boolean) {
  const [known, setKnown] = useState<{ root: string; status: Status } | null>(null);

  useEffect(() => {
    if (root === "" || !ready) return;
    let cancelled = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const keep = (status: Status) => {
      if (!cancelled) setKnown({ root, status });
    };
    const next = () => {
      if (!cancelled) timer = setTimeout(poll, STATUS_POLL_MS);
    };
    const poll = () => {
      knowledgeStatus(root).then(keep).catch(() => {}).finally(next);
    };
    openProject(root)
      .then(keep)
      .catch((failure) => keep({ state: "failed", summary: null, error: asCommandError(failure), finished_at: null }))
      .finally(next);
    return () => {
      cancelled = true;
      clearTimeout(timer);
    };
  }, [root, ready, provider, sendAllowed]);

  return known !== null && known.root === root ? known.status : null;
}

/**
 * The chat to open in a project: the one `wanted`, active or archived, if it is still there, else its newest active
 * one, else (only when `fromArchive`) its newest archived one, else a new one.
 */
async function chatToOpen(root: string, fromArchive: boolean, wanted: string | null = null): Promise<ChatEntry> {
  const isWanted = ({ id }: ChatEntry) => id === wanted;
  const active = await listChats(root, "", false);
  const open = wanted === null ? active[0] : active.find(isWanted);
  if (open) return open;
  const archived = fromArchive ? await listChats(root, "", true) : [];
  return archived.find(isWanted) ?? active[0] ?? archived[0] ?? createChat(root);
}

type ChatPlace = { root: string; provider: Provider; id: string };

/** The chat the window had open before it was reloaded. In `sessionStorage`, which outlives a reload and goes with the program. */
function chatBeforeReload(): ChatPlace | null {
  try {
    return JSON.parse(sessionStorage.getItem(OPEN_CHAT_KEY) ?? "null") as ChatPlace | null;
  } catch {
    return null;
  }
}

function keepOpenChat({ root, provider, id }: ChatPlace) {
  try {
    sessionStorage.setItem(OPEN_CHAT_KEY, JSON.stringify({ root, provider, id }));
  } catch {
    // A window without storage opens the newest chat after a reload.
  }
}

/** The chat open in a project under a provider: its id, and its name until the list brings the current one. */
type OpenChat = ChatPlace & { title: string };

/**
 * The chats of the open project: which one is open, and the project's chats (active and archived) for its name.
 * Each provider keeps chats of its own, so opening a project or changing the provider opens its newest chat anew; only
 * the first one a reloaded window opens is the chat it had open. Nothing is read until the provider is known. `bump`
 * asks the list and the name again; `deleted` moves on from the open chat once it is gone. A record of chats that
 * cannot be read is told as `failure`; `startOver` sets it aside and opens a new one, and `moved` tells where it is
 * kept.
 */
function useChats(root: string, provider: Provider | null) {
  const [open, setOpen] = useState<OpenChat | null>(null);
  const [known, setKnown] = useState<{ root: string; provider: Provider; chats: ChatEntry[] } | null>(null);
  const [refresh, setRefresh] = useState(0);
  const [attempt, setAttempt] = useState(0);
  const [failure, setFailure] = useState<string | null>(null);
  const [setAside, setSetAside] = useState<{ root: string; provider: Provider; path: string } | null>(null);
  const choosing = useRef<{ key: string; chat: Promise<ChatEntry> } | null>(null);
  /** Undefined until read, null once the first project is opened. */
  const beforeReload = useRef<ChatPlace | null | undefined>(undefined);
  if (beforeReload.current === undefined) beforeReload.current = chatBeforeReload();
  const shownRoot = useRef(root);
  shownRoot.current = root;
  const openId = useRef<string | null>(null);
  const ready = root !== "" && provider !== null;

  /** A project closed even for a moment (a mode switch, a reset) may come back with other chats: nothing is kept. */
  useEffect(() => {
    if (root !== "") return;
    setOpen(null);
    choosing.current = null;
  }, [root]);

  useEffect(() => {
    if (!ready) return;
    let cancelled = false;
    const key = `${root}\u0000${provider}`;
    setFailure(null);
    if (choosing.current?.key !== key) {
      const before = beforeReload.current;
      beforeReload.current = null;
      const wanted = before?.root === root && before.provider === provider ? before.id : null;
      choosing.current = { key, chat: chatToOpen(root, true, wanted) };
    }
    const { chat } = choosing.current;
    chat
      .then((entry) => {
        if (cancelled) return;
        setOpen({ root, provider, id: entry.id, title: entry.title });
        setRefresh((count) => count + 1);
      })
      .catch((error) => {
        if (!cancelled) setFailure(errorMessage(error));
      })
      .finally(() => {
        if (choosing.current?.chat === chat) choosing.current = null;
      });
    return () => {
      cancelled = true;
    };
  }, [ready, root, provider, attempt]);

  useEffect(() => {
    if (!ready) return;
    let cancelled = false;
    Promise.all([listChats(root, "", false), listChats(root, "", true)])
      .then(([active, archived]) => {
        if (!cancelled) setKnown({ root, provider, chats: [...active, ...archived] });
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [ready, root, provider, refresh]);

  const bump = useCallback(() => setRefresh((count) => count + 1), []);

  const current = open !== null && open.root === root && open.provider === provider ? open : null;
  openId.current = current?.id ?? null;
  useEffect(() => {
    if (current !== null) keepOpenChat(current);
  }, [current]);
  const knownNow = known !== null && known.root === root && known.provider === provider ? known.chats : null;

  const select = useCallback(
    (id: string) => {
      if (provider === null) return;
      const title = knownNow?.find((entry) => entry.id === id)?.title;
      setOpen({ root, provider, id, title: title ?? "" });
    },
    [root, provider, knownNow],
  );

  const deleted = useCallback(
    async (id: string) => {
      setRefresh((count) => count + 1);
      if (provider === null || current?.id !== id) return;
      try {
        const next = await chatToOpen(root, false);
        if (shownRoot.current === root) setOpen({ root, provider, id: next.id, title: next.title });
        setRefresh((count) => count + 1);
      } catch (error) {
        setFailure(errorMessage(error));
      }
    },
    [root, provider, current],
  );

  const startOver = useCallback(async () => {
    if (provider === null) return;
    try {
      const path = await startChatsOver(root);
      setSetAside({ root, provider, path });
      setAttempt((count) => count + 1);
    } catch (error) {
      setFailure(errorMessage(error));
    }
  }, [root, provider]);

  const listed = knownNow?.find((entry) => entry.id === current?.id);
  const title = listed?.title ?? (current?.title || null);
  const moved = setAside?.root === root && setAside.provider === provider ? setAside.path : null;
  return { id: current?.id ?? null, openId, title, refresh, failure, moved, bump, select, deleted, startOver };
}

/** `reads` counts each path's openings past the first: each one asks its tab to read the file anew. */
type DocumentTabs = { key: string; paths: string[]; active: string | null; reads: Record<string, number> };
const NO_PATHS: string[] = [];
const NO_READS: Record<string, number> = {};

/**
 * The documents open as tabs beside the chat, by path, and which tab is shown: a path, or null for the chat. They are
 * the window's state: kept for the open project under its provider only, never stored.
 */
function useDocumentTabs(project: string, provider: Provider | null) {
  const key = `${project}\u0000${provider ?? ""}`;
  const none = useCallback((): DocumentTabs => ({ key, paths: [], active: null, reads: {} }), [key]);
  const [tabs, setTabs] = useState<DocumentTabs>(none);
  /** Tabs of another project or provider are as good as none, and each change starts from the current ones. */
  const change = useCallback(
    (next: (now: DocumentTabs) => Partial<Omit<DocumentTabs, "key">>) =>
      setTabs((before) => {
        const now = before.key === key ? before : none();
        return { ...now, ...next(now) };
      }),
    [key, none],
  );
  const current = tabs.key === key ? tabs : null;

  /**
   * Another project or provider, even for a moment (a reset closes the project and opens it again), drops every tab, so
   * none comes back on a return.
   */
  useEffect(() => {
    setTabs(none());
  }, [none]);

  /** Opening an open path shows its tab and reads the file again, so neither a passing refusal nor an older text stays. */
  const open = useCallback(
    (path: string) =>
      change((now) =>
        now.paths.includes(path)
          ? { active: path, reads: { ...now.reads, [path]: (now.reads[path] ?? 0) + 1 } }
          : { paths: [...now.paths, path], active: path },
      ),
    [change],
  );
  /** Reads the file of an open tab again, whichever is shown. */
  const reread = useCallback(
    (path: string) =>
      change((now) => (now.paths.includes(path) ? { reads: { ...now.reads, [path]: (now.reads[path] ?? 0) + 1 } } : {})),
    [change],
  );
  /** Closing the shown tab goes back to the chat. */
  const close = useCallback(
    (path: string) =>
      change((now) => ({ paths: now.paths.filter((one) => one !== path), active: now.active === path ? null : now.active })),
    [change],
  );
  const showChat = useCallback(() => change(() => ({ active: null })), [change]);
  const show = useCallback((path: string) => change(() => ({ active: path })), [change]);
  /** A document renamed keeps its place among the tabs under its new path, shown if it was. */
  const rename = useCallback(
    (from: string, to: string) =>
      change((now) => ({
        paths: now.paths.map((one) => (one === from ? to : one)),
        active: now.active === from ? to : now.active,
      })),
    [change],
  );

  return {
    paths: current?.paths ?? NO_PATHS,
    active: current?.active ?? null,
    reads: current?.reads ?? NO_READS,
    open,
    reread,
    close,
    rename,
    show,
    showChat,
  };
}

const WITHOUT_NOTEBOOK: ReadonlySet<LoginOutcome> = new Set<WithoutNotebook>(["expired", "unchecked", "not_installed"]);

const isWithoutNotebook = (login: LoginOutcome | null): login is WithoutNotebook => login !== null && WITHOUT_NOTEBOOK.has(login);

type Profile = "checking" | "ready" | "needs_login" | "expired";

const PROFILE_TEXT: Record<Profile, string> = {
  checking: "проверяю аккаунты…",
  ready: "аккаунты подключены",
  needs_login: "нужен вход",
  expired: "вход истёк",
};

/** A window gone on without the notebook says so first, whatever the saved cookies suggest. */
function profileState(found: Accounts | null, login: LoginOutcome | null): Profile {
  if (login === "expired") return "expired";
  if (isWithoutNotebook(login)) return "needs_login";
  if (found === null) return "checking";
  const notebookReady = found.notebook.state !== "unknown";
  return notebookReady && found.claude_code.state === "found" ? "ready" : "needs_login";
}

/**
 * The window: chats and files on the left, the open chat with the knowledge status in the middle, «Создать» on the
 * right; both sides collapse into rails. It holds what the panels share — the project, the settings, both consents
 * and the knowledge — and hands it down, so a panel never reaches for another's state.
 */
export function Shell() {
  const [root, setRoot] = useState("");
  const { settings, error: settingsError, saving, blocking, save } = useSettings();
  const mode = settings?.mode ?? null;
  const provider = mode === null ? null : providerOf(mode);
  /** The own folder picked in the test mode's «Папка», opened once the normal mode is on. */
  const ownFolder = useRef<string | null>(null);
  /** The settings and their writer as of the last render, for an own folder picked after a dialog and a question. */
  const latestSettings = useRef({ settings, save });
  latestSettings.current = { settings, save };
  const testProject = useTestProject(mode, setRoot, ownFolder);
  /** Kept apart from opening it in the app, which waits for the notebook's login. */
  useEffect(() => {
    if (mode === "normal" && root !== "") rememberProject(root).catch(() => {});
  }, [mode, root]);
  useVisibleTheme(settings?.theme ?? null);
  const notebook = useConsent(root, provider, NOTEBOOK_CONSENT);
  const editModel = useConsent(root, provider, EDIT_MODEL_CONSENT);
  const notebookKnown = !notebook.needed || notebook.consent !== null;
  const sendAllowed = !notebook.needed || notebook.consent?.allowed === true;
  const refused = notebook.needed && notebook.consent?.answered === true && !notebook.consent.allowed;
  /** Null until the startup screen is through; the project opens only once the login is known not to be expired. */
  const [login, setLogin] = useState<LoginOutcome | null>(null);
  const [loginAgain, setLoginAgain] = useState<Reopened>(null);
  if (login === null && provider === "fake") setLogin("not_needed");
  const loginPassed = login !== null && !isWithoutNotebook(login);
  const knowledge = useKnowledge(root, settings !== null && notebookKnown && loginPassed, provider, sendAllowed);
  const shownStatus: ShownStatus | null = isWithoutNotebook(login)
    ? { state: login === "expired" ? "login_expired" : "login_needed", summary: null, error: null, finished_at: null }
    : notebook.needed && notebook.consent?.allowed === false
        ? { state: "not_sent", summary: knowledge?.summary ?? null, error: null, finished_at: knowledge?.finished_at ?? null }
        : knowledge;
  /** Grows with each login made over the window, so a question refused for the login goes again. */
  const [loginRestored, setLoginRestored] = useState(0);
  /** The login shows once each time the app comes to need a person, however many polls repeat it. */
  const loginWasNeeded = useRef(false);
  useEffect(() => {
    if (knowledge === null) return;
    const needed = knowledge.login_needed === true;
    const cameToNeed = needed && !loginWasNeeded.current;
    loginWasNeeded.current = needed;
    if (cameToNeed && loginPassed && loginAgain === null) setLoginAgain("expired");
  }, [knowledge, loginPassed, loginAgain]);

  const [leftOpen, setLeftOpen] = useStoredOpen(LEFT_OPEN_KEY);
  const [rightOpen, setRightOpen] = useStoredOpen(RIGHT_OPEN_KEY);
  const room = useRoom();
  /** The side opened over the chat while the window is too small for it to stand beside; the stored choice stays. */
  const [over, setOver] = useState<Side | null>(null);
  const folded = (side: Side) => (side === "right" ? room !== "wide" : room === "narrow");
  const leftShown = folded("left") ? over === "left" : leftOpen;
  const rightShown = folded("right") ? over === "right" : rightOpen;
  const openSide = (side: Side) => {
    if (folded(side)) setOver(side);
    else if (side === "left") setLeftOpen(true);
    else setRightOpen(true);
  };
  const closeSide = (side: Side) => {
    if (folded(side)) setOver(null);
    else if (side === "left") setLeftOpen(false);
    else setRightOpen(false);
  };

  useEffect(() => setOver(null), [room]);

  useEffect(() => {
    if (over === null) return;
    const onKey = (event: globalThis.KeyboardEvent) => {
      if (event.key === "Escape" && !document.querySelector('[role="dialog"], [role="alertdialog"]')) setOver(null);
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [over]);
  const [tab, setTab] = useState<"chats" | "files">("chats");
  const [settingsTab, setSettingsTab] = useState<SettingsTab | null>(null);
  const running = useRunningOperation(settingsTab !== null);
  const [foundAccounts, setFoundAccounts] = useState<Accounts | null>(null);
  const [pickError, setPickError] = useState<string | null>(null);
  const [filesRefresh, setFilesRefresh] = useState(0);
  const [feedRefresh, setFeedRefresh] = useState(0);
  /** The open chat's actions of the feed's row, kept by the window so the row is not the only place that knows them. */
  const [chatActions, setChatActions] = useState<ActionSet>(NO_ACTIONS);
  /** The feed's own actions, for the rail that starts them while the feed is folded. */
  const [feedActions, setFeedActions] = useState<ActionSet>(NO_ACTIONS);
  /** Whether a question of the open chat waits for the notebook: the summary and the analysis wait for it. */
  const [asking, setAsking] = useState(false);
  const notebookBusy = feedActions.creating.some(({ kind }) => kind === "sum" || kind === "report");
  const syncing = knowledge?.state === "syncing" || knowledge?.state === "marking";
  /** A creation the person stopped, told over the chat for a few seconds. */
  const stopNotice = latestNotice(feedActions.notice, chatActions.notice);
  const feedChanged = useCallback(() => setFeedRefresh((count) => count + 1), []);
  const project = root.trim();
  const chats = useChats(project, provider);
  const documents = useDocumentTabs(project, provider);
  const podcast = usePodcast(project, knowledge?.summary?.project ?? lastSegment(project), feedChanged);
  const openPodcast = podcast.opened;
  /** The open documents holding edits not saved, as their tabs tell. */
  const [dirtyDocuments, setDirtyDocuments] = useState<ReadonlySet<string>>(() => new Set());
  const markDirty = useCallback(
    (path: string, dirty: boolean) =>
      setDirtyDocuments((before) => {
        if (before.has(path) === dirty) return before;
        const next = new Set(before);
        if (dirty) next.add(path);
        else next.delete(path);
        return next;
      }),
    [],
  );
  const unsavedDocuments = useMemo(() => [...dirtyDocuments], [dirtyDocuments]);
  const { reread: rereadDocument } = documents;
  const documentTabs = useMemo(() => ({ edited: dirtyDocuments, reread: rereadDocument }), [dirtyDocuments, rereadDocument]);
  /** Each open document's own save, by path, for «Сохранить и закрыть». */
  const documentSavers = useRef(new Map<string, () => Promise<boolean>>());
  const { show: showDocument } = documents;
  const closing = useClosing(
    unsavedDocuments.map((path) => ({
      path,
      save: async () => {
        const saved = await (documentSavers.current.get(path)?.() ?? Promise.resolve(true));
        if (!saved) showDocument(path);
        return saved;
      },
    })),
  );
  /** Documents with edits the window asked about before it goes on with `then`. */
  const [leaving, setLeaving] = useState<{ paths: string[]; then: () => void } | null>(null);

  /** Goes on with `then` at once, unless some of `paths` hold edits not saved: then it asks first. */
  function leaveDocuments(paths: readonly string[], then: () => void) {
    const unsaved = paths.filter((path) => dirtyDocuments.has(path));
    if (unsaved.length === 0) then();
    else setLeaving({ paths: unsaved, then });
  }

  /** Saves every document asked about; one that does not save is shown with why, and nothing goes on. */
  async function saveAndLeave() {
    if (leaving === null) return;
    for (const path of leaving.paths) {
      const saved = await (documentSavers.current.get(path)?.() ?? Promise.resolve(true));
      if (!saved) {
        documents.show(path);
        setLeaving(null);
        return;
      }
    }
    setLeaving(null);
    leaving.then();
  }

  function leaveUnsaved() {
    if (leaving === null) return;
    setLeaving(null);
    leaving.then();
  }

  /**
   * Goes on with `then`, which closes the project and so every tab, once the edits in them are saved or let go; the
   * settings close for the question, so it is seen.
   */
  function leaveProject(then: () => void) {
    if (documents.paths.some((path) => dirtyDocuments.has(path))) setSettingsTab(null);
    leaveDocuments(documents.paths, then);
  }

  /**
   * The settings' reset of the test project. With edits open it asks first; the settings close for the question, so a
   * reset that fails after it is not told there.
   */
  function resetTestProject(): Promise<void> {
    if (!documents.paths.some((path) => dirtyDocuments.has(path))) return testProject.reset();
    leaveProject(() => void testProject.reset().catch(() => {}));
    return Promise.resolve();
  }

  /** A chat opened from anywhere is shown at once, over any open document. */
  const openChat = (id: string) => {
    documents.showChat();
    chats.select(id);
  };
  const [answerSources, setAnswerSources] = useState<AnswerSource[] | null>(null);
  const [rereadChat, setRereadChat] = useState(0);
  const { bump: bumpChats, openId: openChatId } = chats;
  const chatSaved = useCallback(
    (saved: string, panelOpen: boolean) => {
      bumpChats();
      if (!panelOpen && openChatId.current === saved) setRereadChat((count) => count + 1);
    },
    [bumpChats, openChatId],
  );
  useEffect(() => {
    setAnswerSources(null);
  }, [project, provider, chats.id]);
  const [focusRequest, setFocusRequest] = useState<FocusRequest | null>(null);
  /** A summary an earlier version kept in the chat, asked to show in the feed's panel. */
  const [summaryRequest, setSummaryRequest] = useState<SummaryRequest>();
  const summaryRequests = useRef(0);
  /**
   * A mismatch or a step of a summary to discuss, attached to the question of the chat open when it was asked (or, with
   * none open yet, of the next one to open), and of that chat only; let go once another chat is open, so coming back
   * does not attach it again.
   */
  const [discussed, setDiscussed] = useState<(AttachRequest & { chat: string | null }) | null>(null);
  const discussRequests = useRef(0);
  useEffect(() => {
    setDiscussed((current) => {
      if (current === null || current.chat === chats.id) return current;
      return current.chat === null ? { ...current, chat: chats.id } : null;
    });
  }, [chats.id]);
  const focusRequests = useRef(0);
  const [askingEditModel, setAskingEditModel] = useState(false);
  const answerEditModel = useRef<((allowed: boolean) => void) | null>(null);

  const loadAccounts = useCallback(() => {
    readAccounts()
      .then(setFoundAccounts)
      .catch(() => {});
  }, []);

  useEffect(loadAccounts, [loadAccounts, provider]);

  const finishedAt = knowledge?.finished_at ?? null;
  useEffect(() => {
    if (finishedAt !== null) setFilesRefresh((current) => current + 1);
  }, [finishedAt]);

  function openSettings(tabToShow: SettingsTab) {
    setSettingsTab(tabToShow);
    loadAccounts();
  }

  /** A deleted chat leaves its summaries and documents in the feed without it, so the feed is read again. */
  function chatDeleted(id: string) {
    void chats.deleted(id);
    feedChanged();
  }

  /** Shows a file in the tree; `outside` for one known to be in no package, such as a summary. */
  function showFile(path: string, outside = false) {
    setTab("files");
    openSide("left");
    setFocusRequest({ path, id: ++focusRequests.current, outside });
  }

  async function pickProjectFolder() {
    setPickError(null);
    try {
      const picked = await pickFolder();
      if (picked) leaveProject(() => setRoot(picked));
    } catch (failure) {
      setPickError(errorMessage(failure));
    }
  }

  /**
   * The test mode's way to an own folder: the system picker first, so closing it changes nothing; a folder picked takes
   * the app to the normal mode, which opens it. Edits not saved are asked about first, as for any change of mode.
   */
  async function openOwnFolder() {
    setPickError(null);
    let picked: string | null;
    try {
      picked = await pickFolder();
    } catch (failure) {
      setPickError(errorMessage(failure));
      return;
    }
    if (!picked) return;
    const folder = picked;
    leaveProject(() => {
      const { settings: current, save: write } = latestSettings.current;
      if (current === null || current.mode !== "test") return;
      ownFolder.current = folder;
      void write({ ...current, mode: "normal" }).then((kept) => {
        if (!kept && ownFolder.current === folder) ownFolder.current = null;
      });
    });
  }

  const askEditModelConsent = useCallback(
    () =>
      new Promise<boolean>((resolve) => {
        answerEditModel.current = resolve;
        setAskingEditModel(true);
      }),
    [],
  );

  async function answerEditModelConsent(allowed: boolean) {
    const kept = await editModel.change(allowed);
    if (!kept) return;
    setAskingEditModel(false);
    answerEditModel.current?.(allowed);
    answerEditModel.current = null;
  }

  const notebookState: NotebookConsent = sendAllowed ? "given" : notebookKnown ? "missing" : "unknown";
  const editModelState: EditModelConsent = !editModel.needed
    ? "given"
    : editModel.consent === null
      ? "unknown"
      : editModel.consent.allowed
        ? "given"
        : editModel.consent.answered
          ? "missing"
          : "unasked";

  const asksNotebook = notebook.needed && root !== "" && notebook.consent?.answered === false;
  /** The layers need Claude Code and the person has not been asked: asked once the notebook's question is through. */
  const asksForLayers =
    !asksNotebook && editModel.needed && editModel.consent?.answered === false && knowledge?.layers?.state === "needs_consent";
  const toggleSettings = () => (settingsTab === null ? openSettings("profile") : setSettingsTab(null));
  const shownProfile = profileState(foundAccounts, login);

  if (login === null && settingsError === null) {
    return <Startup provider={provider} reopened={null} onDone={setLogin} />;
  }

  function loginDone(outcome: LoginOutcome) {
    setLogin(outcome);
    setLoginAgain(null);
    if (outcome === "signed_in") setLoginRestored((count) => count + 1);
  }

  /** Without `notebooklm` no login helps: the header leads to where its path is set. */
  function backToLogin() {
    if (login === "not_installed") openSettings("mode");
    else if (login === "expired" || login === "unchecked") setLoginAgain(login);
  }

  return (
    <DocumentTabsContext value={documentTabs}>
    <UnsavedContext value={closing.context}>
    <div className={`shell${openPodcast !== null && !openPodcast.expanded ? " shell--with-bar" : ""}`}>
      {over !== null && <div className="pane-scrim" data-testid="pane-scrim" onMouseDown={() => setOver(null)} />}
      {folded("left") && over === "left" && <div aria-hidden="true" className="pane-spacer" />}
      <aside
        aria-label="Чаты и файлы"
        className={`pane pane--left${leftShown ? "" : " pane--collapsed"}${folded("left") && leftShown ? " pane--over" : ""}`}
      >
        {!leftShown && (
          <nav aria-label="Свёрнутая левая панель" className="rail">
            <IconButton label="Развернуть левую панель" icon="expandLeft" onClick={() => openSide("left")} />
            <IconButton
              label="Чаты"
              icon="chats"
              onClick={() => {
                setTab("chats");
                openSide("left");
              }}
            />
            <IconButton
              label="Файлы проекта"
              icon="files"
              onClick={() => {
                setTab("files");
                openSide("left");
              }}
            />
          </nav>
        )}
        <div className="pane-content" hidden={!leftShown}>
          <div className="pane-head">
            <span className="wordmark">
              Living<em>Docs</em>
            </span>
            <IconButton label="Свернуть левую панель" icon="collapseLeft" onClick={() => closeSide("left")} />
          </div>
          <div role="tablist" aria-label="Чаты и файлы" className="segmented pane-tabs">
            {(
              [
                ["chats", "Чаты"],
                ["files", "Файлы"],
              ] as const
            ).map(([name, label]) => (
              <button
                key={name}
                id={`left-tab-${name}`}
                type="button"
                role="tab"
                aria-selected={tab === name}
                aria-controls={`left-panel-${name}`}
                className="segmented-item"
                onClick={() => setTab(name)}
              >
                {label}
              </button>
            ))}
          </div>
          <div className={`pane-body${refused ? " is-dimmed" : ""}`} inert={refused}>
            <div role="tabpanel" id="left-panel-chats" aria-labelledby="left-tab-chats" hidden={tab !== "chats"}>
              {chats.moved !== null && <p className="files-note">Повреждённый файл сохранён: {chats.moved}</p>}
              {chats.failure !== null ? (
                <div className="chats-problem">
                  <p role="alert" className="error">
                    {chats.failure}
                  </p>
                  <button type="button" className="button-quiet" onClick={() => void chats.startOver()}>
                    Начать заново
                  </button>
                </div>
              ) : (
                <ChatList
                  root={project}
                  openId={chats.id}
                  refresh={chats.refresh}
                  onOpen={openChat}
                  onChanged={chats.bump}
                  onDeleted={chatDeleted}
                />
              )}
            </div>
            <div role="tabpanel" id="left-panel-files" aria-labelledby="left-tab-files" hidden={tab !== "files"}>
              <ProjectFiles
                root={root}
                provider={provider}
                refresh={filesRefresh}
                sources={answerSources}
                focusPath={focusRequest}
              />
            </div>
          </div>
        </div>
        <div className="profile">
          <button type="button" className="profile-button" aria-label="Профиль и настройки" aria-expanded={settingsTab !== null} onClick={toggleSettings}>
            <span aria-hidden="true" className="avatar">
              <Icon name="person" size={16} />
            </span>
            <span className="profile-text">
              <span className="profile-name">Мой профиль</span>
              <span className={`profile-state${shownProfile === "needs_login" || shownProfile === "expired" ? " profile-state--warn" : ""}`}>
                {PROFILE_TEXT[shownProfile]}
              </span>
            </span>
          </button>
        </div>
        {settingsError && settingsTab === null && (
          <p role="alert" className="error profile-error">
            {settingsError}
          </p>
        )}
      </aside>

      <main className="center">
        <header className="center-head">
          <h1 className="center-title">{chats.title ?? NO_CHAT_TITLE}</h1>
          {root === "" && mode === "test" ? (
            testProject.failure !== null ? (
              <span role="alert" className="error test-project-error">
                {testProject.failure}
                <button type="button" className="button-quiet" onClick={testProject.retry}>
                  Повторить
                </button>
              </span>
            ) : (
              <span role="status" className="settings-sub">
                Открываю тестовый проект…
              </span>
            )
          ) : root === "" ? (
            <button type="button" className="button-quiet" onClick={() => void pickProjectFolder()}>
              Открыть папку проекта…
            </button>
          ) : (
            <KnowledgeStatus status={shownStatus} onAllow={() => openSettings("consents")} onLogin={backToLogin} onLayers={() => openSettings("layers")} />
          )}
        </header>
        {documents.paths.length > 0 && (
          <div role="tablist" aria-label="Открытые" className="center-tabs">
            <button
              type="button"
              role="tab"
              id="center-tab-chat"
              aria-selected={documents.active === null}
              aria-controls="center-panel-chat"
              className="center-tab"
              onClick={documents.showChat}
            >
              Чат: {chats.title ?? NO_CHAT_TITLE}
            </button>
            {documents.paths.map((path, index) => (
              <div key={path} className={`center-tab-doc${documents.active === path ? " is-active" : ""}`}>
                <button
                  type="button"
                  role="tab"
                  id={`center-tab-doc-${index}`}
                  aria-selected={documents.active === path}
                  aria-controls={`center-panel-doc-${index}`}
                  className="center-tab"
                  title={path}
                  onClick={() => documents.show(path)}
                >
                  {lastSegment(path)}
                  {dirtyDocuments.has(path) && " ●"}
                </button>
                <button
                  type="button"
                  className="center-tab-close"
                  aria-label={`Закрыть ${lastSegment(path)}`}
                  title="Закрыть"
                  onClick={() => leaveDocuments([path], () => documents.close(path))}
                >
                  ×
                </button>
              </div>
            ))}
          </div>
        )}
        {leaving !== null && (
          <div role="group" aria-label="Несохранённые правки" className="unsaved-bar">
            <p className="unsaved-bar-text">
              {leaving.paths.length === 1
                ? `В ${lastSegment(leaving.paths[0])} есть несохранённые правки`
                : `Несохранённые правки в ${leaving.paths.map(lastSegment).join(", ")}`}
            </p>
            <button type="button" className="button-primary" onClick={() => void saveAndLeave()}>
              Сохранить и закрыть
            </button>
            <button type="button" className="button-quiet" onClick={leaveUnsaved}>
              Не сохранять
            </button>
            <button type="button" className="button-quiet" onClick={() => setLeaving(null)}>
              Отмена
            </button>
          </div>
        )}
        <div className={`center-body${refused ? " is-dimmed" : ""}`} inert={refused}>
          {documents.paths.map((path, index) => (
            <div
              key={path}
              role="tabpanel"
              id={`center-panel-doc-${index}`}
              aria-labelledby={`center-tab-doc-${index}`}
              className="center-pane center-doc"
              hidden={documents.active !== path}
            >
              <DocumentTab
                root={project}
                path={path}
                read={documents.reads[path] ?? 0}
                onFailed={feedChanged}
                onDirty={(dirty) => markDirty(path, dirty)}
                onSaver={(save) => {
                  if (save === null) documentSavers.current.delete(path);
                  else documentSavers.current.set(path, save);
                }}
              />
            </div>
          ))}
          <div
            role={documents.paths.length > 0 ? "tabpanel" : undefined}
            id="center-panel-chat"
            aria-labelledby={documents.paths.length > 0 ? "center-tab-chat" : undefined}
            className="center-pane"
            hidden={documents.active !== null}
          >
          {project === "" || chats.id !== null ? (
            <ChatPanel
              key={`${root}\u0000${provider ?? ""}\u0000${chats.id ?? ""}`}
              root={root}
              chat={chats.id ?? ""}
              provider={provider}
              blocked={blocking}
              notebookBusy={notebookBusy}
              notebookConsent={notebookState}
              editModelConsent={editModelState}
              onAskEditModelConsent={askEditModelConsent}
              onDocumentWritten={() => {
                setFilesRefresh((current) => current + 1);
                feedChanged();
              }}
              onActions={setChatActions}
              onCreated={feedChanged}
              onAsking={setAsking}
              onOpenSummary={(path, at) => {
                openSide("right");
                setSummaryRequest({ path, at, id: ++summaryRequests.current });
              }}
              onSourcesChange={setAnswerSources}
              onChatChanged={chatSaved}
              reread={rereadChat}
              onLoginRequired={() => setLoginAgain((current) => current ?? "expired")}
              loginRestored={loginRestored}
              attach={discussed !== null && discussed.chat === chats.id ? discussed : undefined}
            />
          ) : chats.failure !== null ? (
            <p role="alert" className="error">
              {chats.failure}
            </p>
          ) : (
            <p role="status" className="chat-empty">
              Открываю чат…
            </p>
          )}
          </div>
        </div>
        {stopNotice !== null && (
          <p role="status" className="stop-notice">
            <span>{stopNoticeText(stopNotice)}</span>
            <button type="button" className="stop-notice-again" onClick={stopNotice.again}>
              Запустить снова
            </button>
          </p>
        )}
      </main>

      {folded("right") && over === "right" && <div aria-hidden="true" className="pane-spacer pane-spacer--right" />}
      <aside
        aria-label="Создать"
        className={`pane pane--right${rightShown ? "" : " pane--collapsed"}${folded("right") && rightShown ? " pane--over" : ""}`}
      >
        {!rightShown && (
          <nav aria-label="Свёрнутая панель создания" className="rail feed-rail">
            <IconButton
              label="Развернуть панель создания"
              icon="expandRight"
              onClick={() => {
                openSide("right");
                feedChanged();
              }}
            />
            <div className={`rail-actions${refused ? " is-dimmed" : ""}`} inert={refused}>
              <FeedRailActions
                actions={inRowOrder([...chatActions.actions, ...feedActions.actions])}
                creating={[...chatActions.creating, ...feedActions.creating]}
                playing={podcast.playingPath === null ? [] : ["pod"]}
              />
            </div>
          </nav>
        )}
        <div className="pane-content" hidden={!rightShown}>
          <div className="pane-head">
            <h2 className="pane-title">Создать</h2>
            <IconButton label="Свернуть правую панель" icon="collapseRight" onClick={() => closeSide("right")} />
          </div>
          <div className={`pane-body studio${refused ? " is-dimmed" : ""}`} inert={refused}>
            <FeedPanel
              root={root}
              provider={provider}
              blocked={blocking}
              refresh={feedRefresh}
              asking={asking}
              syncing={syncing}
              notebookConsent={notebookState}
              chatActions={chatActions}
              onActions={setFeedActions}
              onRunTold={() => openSide("right")}
              summaryRequest={summaryRequest}
              chat={chats.id}
              onDecided={() => {
                documents.showChat();
                setOver(null);
                chats.bump();
                setRereadChat((count) => count + 1);
              }}
              onDiscuss={(attachment) => {
                documents.showChat();
                setOver(null);
                setDiscussed({ attachment, id: ++discussRequests.current, chat: chats.id });
              }}
              onShowFile={(path) => showFile(path, true)}
              onDeleted={(item) => {
                if (item.kind === "summary") setRereadChat((count) => count + 1);
                if (item.kind === "podcast") podcast.forget(item.path);
                if (item.kind === "document") {
                  markDirty(item.path, false);
                  documents.close(item.path);
                  setFilesRefresh((current) => current + 1);
                }
              }}
              onRenamed={(item, path) => {
                if (item.kind === "summary") setRereadChat((count) => count + 1);
                if (item.kind === "podcast") podcast.rename(item.path, path);
                if (item.kind === "document") {
                  documents.rename(item.path, path);
                  setFilesRefresh((current) => current + 1);
                }
              }}
              unsavedDocuments={unsavedDocuments}
              onOpenDocument={documents.open}
              onOpenPodcast={podcast.open}
              playingPodcast={podcast.playingPath}
            />
          </div>
        </div>
      </aside>

      {openPodcast !== null && (
        <PodcastPlayer
          key={openPodcast.shown.path}
          podcast={openPodcast.shown}
          expanded={openPodcast.expanded}
          verdict={openPodcast.verdict}
          onExpand={() => podcast.expand(openPodcast.shown.path)}
          onCollapse={() => podcast.collapse(openPodcast.shown.path)}
          onClose={podcast.close}
          onPlayingChange={(playing) => podcast.playingChanged(openPodcast.shown.path, playing)}
          onFailed={() => podcast.failed(openPodcast.shown.path)}
        />
      )}

      {settingsTab !== null && (
        <SettingsPopover
          tab={settingsTab}
          onTab={setSettingsTab}
          onClose={() => setSettingsTab(null)}
          settings={settings}
          settingsError={settingsError}
          saving={saving}
          onSave={(next) => {
            if (settings !== null && next.mode !== settings.mode) leaveProject(() => void save(next));
            else void save(next);
          }}
          accounts={foundAccounts}
          root={root}
          onPickFolder={() => void pickProjectFolder()}
          onOpenOwnFolder={() => void openOwnFolder()}
          pickError={pickError}
          onChatsChanged={chats.bump}
          onChatDeleted={chatDeleted}
          running={running}
          onResetTestProject={resetTestProject}
          notebookConsent={notebook.needed ? notebook : null}
          editModelConsent={editModel.needed ? editModel : null}
          knowledge={knowledge}
          withoutNotebook={isWithoutNotebook(login)}
        />
      )}

      {asksNotebook && (
        <ConsentPrompt
          title="Разрешить отправлять проект в Gemini Notebook?"
          text="Чтобы отвечать о проекте, LivingDocs отправляет его документы и код в блокнот Gemini Notebook — без паролей и токенов. Ответ сохранится для этого проекта, изменить его можно в настройках проекта."
          allowLabel="Разрешить"
          denyLabel="Не разрешать"
          busy={notebook.saving}
          error={notebook.error}
          onAllow={() => void notebook.change(true)}
          onDeny={() => void notebook.change(false)}
        />
      )}

      {(askingEditModel || asksForLayers) && (
        <ConsentPrompt
          title="Разрешить Claude Code читать проект?"
          text="Claude Code размечает слои проекта — где документация заказчика, техническая документация и код — и предлагает правки. Для этого он читает документы и код проекта — без паролей и токенов. Каждый прогон расходует лимит вашей подписки. Ответ сохранится для этого проекта, изменить его можно в настройках проекта."
          allowLabel="Разрешить и продолжить"
          denyLabel="Не сейчас"
          busy={editModel.saving}
          error={editModel.error}
          onAllow={() => void answerEditModelConsent(true)}
          onDeny={() => void answerEditModelConsent(false)}
        />
      )}

      {(notebook.damaged || editModel.damaged) && (
        <ConfirmDialog
          title="Заменить повреждённый файл настроек?"
          message="Файл .livingdocs.json не читается. Кроме разрешений в нём хранится разметка слоёв: после замены слои, поставленные вручную, перестанут действовать, и синхронизация пойдёт по папкам."
          note="Прежний файл останется рядом как .livingdocs.damaged.json (если такой уже есть — .livingdocs.damaged-2.json и дальше) — из него можно вернуть слои."
          confirmLabel="Заменить файл"
          cancelLabel="Оставить как есть"
          onConfirm={() => (notebook.damaged ? notebook : editModel).answerDamaged(true)}
          onCancel={() => (notebook.damaged ? notebook : editModel).answerDamaged(false)}
        />
      )}

      {loginAgain !== null && (
        <div className="startup-overlay">
          <Startup provider={provider} reopened={loginAgain} onDone={loginDone} />
        </div>
      )}
      {closing.question}
    </div>
    </UnsavedContext>
    </DocumentTabsContext>
  );
}
