import { useCallback, useEffect, useRef, useState } from "react";

import {
  CreationStage,
  analysisState,
  analyzeProject,
  cancelCreation,
  creationsRunning,
  discussionStep,
  errorMessage,
  isCommandError,
  summarizeProject,
  summaryFailure,
} from "./api";
import type { Provider } from "./api";
import { CANCELLED_TEXT, NOTICE_MS, discussionStage } from "./feedActions";

export type RunKind = "summary" | "analysis";

/**
 * A summary or an analysis going on. `own`: started in this window, whose command tells how it ends; one found running
 * after a reload has no known start and is followed by asking. `stopping`: the person stopped one found running.
 */
type Run = { stage: CreationStage; startedAt: number | null; own: boolean; stopping: boolean };

/** How the last run ended, when there is something to tell: a made one leaves its card in the feed. */
export type RunEnd =
  | { state: "failed"; message: string; notSynced: boolean }
  | { state: "stopped"; told: string }
  | { state: "warned"; warnings: string[] };

type Kept = { run: Run | null; end: RunEnd | null };

/** What the app tells of a run it was asked about; a run that ended well leaves its file only. */
type Found = { state: "running"; stage: CreationStage } | { state: "over"; end: RunEnd | null };

const NOTHING: Kept = { run: null, end: null };
const POLL_MS = 1000;

/** Makes it and answers with what to warn of. */
const MAKE: Record<RunKind, (root: string) => Promise<string[]>> = {
  summary: async (root) => (await summarizeProject(root)).warnings,
  analysis: async (root) => {
    await analyzeProject(root);
    return [];
  },
};

const LOOK: Record<RunKind, (root: string, stage: CreationStage) => Promise<Found>> = {
  summary: async (root, stage) => {
    const [kinds, step] = await Promise.all([creationsRunning(root), discussionStep(root)]);
    if (kinds.includes("summary")) return { state: "running", stage: discussionStage(step, stage) };
    // Asked only now: kept while the summary still counted as running, a failure asked for beside that would be missed.
    const failure = await summaryFailure(root);
    return { state: "over", end: failure === null ? null : failedEnd(failure) };
  },
  analysis: async (root) => {
    const found = await analysisState(root);
    if (found.state === "running") return { state: "running", stage: found.stage };
    return { state: "over", end: found.state === "failed" ? failedEnd(found) : null };
  },
};

/**
 * A mark of a run this window started or found going and has not heard the end of. In `sessionStorage`, which outlives
 * a reload and goes with the program, as the failures the app keeps do.
 */
export function unheard(mark: string): boolean {
  try {
    return sessionStorage.getItem(mark) !== null;
  } catch {
    return false;
  }
}

export function setUnheard(mark: string, now: boolean) {
  try {
    if (now) sessionStorage.setItem(mark, "1");
    else sessionStorage.removeItem(mark);
  } catch {
    // A window without storage tells an end met after a reload as an old one.
  }
}

export const markOf = (kind: RunKind | "media", key: string) => `livingdocs.run\u0000${kind}\u0000${key}`;

/** What a run belongs to: each folder under its provider keeps its own. */
export const runKey = (provider: Provider | null, root: string) => `${provider ?? ""}\u0000${root}`;

function failedEnd(failure: unknown): RunEnd {
  return { state: "failed", message: errorMessage(failure), notSynced: isCommandError(failure, "not_synced") };
}

/**
 * The project's summary or analysis: what runs now, how the last one ended, and how to start and stop it. Each folder
 * under its provider keeps its own, so a run goes on unseen while another project is open. `onMade` hears of one made
 * for the project shown, `onTold` of one that ended with something to tell, a failure or a warning, but not of an old
 * failure found on opening: one that came while the window was being reloaded is not old. `withdrawn`: the notebook's
 * consent is not given, so a run found running that ends now was stopped with it.
 */
export function useProjectRun(
  kind: RunKind,
  root: string,
  provider: Provider | null,
  { onMade, onTold }: { onMade: () => void; onTold: () => void },
  withdrawn = false,
) {
  const key = runKey(provider, root);
  const [kept, setKept] = useState<Record<string, Kept>>({});
  const change = useCallback(
    (of: string, next: (now: Kept) => Kept) => setKept((all) => ({ ...all, [of]: next(all[of] ?? NOTHING) })),
    [],
  );
  const { run, end } = kept[key] ?? NOTHING;
  const runNow = useRef(run);
  runNow.current = run;
  const shownKey = useRef(key);
  shownKey.current = key;
  const tell = useRef({ onMade, onTold });
  tell.current = { onMade, onTold };
  const withdrawnNow = useRef(withdrawn);
  withdrawnNow.current = withdrawn;
  /** Runs started here, so the app's answer about an earlier one is known to be stale. */
  const starts = useRef(0);

  useEffect(() => {
    if (root === "" || provider === null) return;
    let left = false;
    const startsAtOpen = starts.current;
    LOOK[kind](root, "sending")
      .then((found) => {
        if (left || starts.current !== startsAtOpen) return;
        const mark = markOf(kind, key);
        if (found.state === "running") setUnheard(mark, true);
        /* A run still kept here hears of its end itself; a mark without one is left of the window before a reload. */
        else if (runNow.current === null && unheard(mark)) {
          setUnheard(mark, false);
          if (found.end !== null) tell.current.onTold();
          /* The feed may have been read before the file was there. */
          else tell.current.onMade();
        }
        change(key, (now) => {
          if (now.run !== null) return now;
          return found.state === "running"
            ? { run: { stage: found.stage, startedAt: null, own: false, stopping: false }, end: null }
            : { run: null, end: found.end ?? now.end };
        });
      })
      .catch(() => {});
    return () => {
      left = true;
      change(key, (now) => ({ run: now.run?.own ? now.run : null, end: null }));
    };
  }, [kind, key]);

  const going = run !== null;
  const own = run?.own ?? false;
  useEffect(() => {
    if (!going) return;
    let left = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const follow = () => {
      LOOK[kind](root, runNow.current?.stage ?? "sending")
        .then((found) => {
          if (left) return;
          if (found.state === "running") {
            change(key, (now) => (now.run === null ? now : { ...now, run: { ...now.run, stage: found.stage } }));
          } else if (!own) {
            setUnheard(markOf(kind, key), false);
            const stopped = runNow.current?.stopping || withdrawnNow.current;
            change(key, () => ({ run: null, end: found.end ?? (stopped ? { state: "stopped", told: CANCELLED_TEXT } : null) }));
            if (found.end !== null) tell.current.onTold();
            else if (!stopped) tell.current.onMade();
            return;
          }
          timer = setTimeout(follow, POLL_MS);
        })
        .catch(() => {
          if (!left) timer = setTimeout(follow, POLL_MS);
        });
    };
    follow();
    return () => {
      left = true;
      clearTimeout(timer);
    };
  }, [kind, key, going, own]);

  useEffect(() => {
    if (end?.state !== "stopped") return;
    const shown = setTimeout(() => change(key, (now) => (now.end === end ? { ...now, end: null } : now)), NOTICE_MS);
    return () => clearTimeout(shown);
  }, [end, key]);

  async function start() {
    if (root === "" || run !== null) return;
    starts.current += 1;
    change(key, () => ({ run: { stage: "sending", startedAt: Date.now(), own: true, stopping: false }, end: null }));
    setUnheard(markOf(kind, key), true);
    try {
      const warnings = await MAKE[kind](root);
      change(key, () => ({ run: null, end: warnings.length === 0 ? null : { state: "warned", warnings } }));
      if (shownKey.current !== key) return;
      tell.current.onMade();
      if (warnings.length > 0) tell.current.onTold();
    } catch (failure) {
      const cancelled = isCommandError(failure, "cancelled");
      change(key, () => ({ run: null, end: cancelled ? { state: "stopped", told: errorMessage(failure) } : failedEnd(failure) }));
      if (!cancelled && shownKey.current === key) tell.current.onTold();
    } finally {
      /* However it ended, this window has heard. */
      setUnheard(markOf(kind, key), false);
    }
  }

  /**
   * One started here hears of its stop from its command. A summary found running is let go at once, so the next one is
   * not held while the app unwinds it; an analysis holds the app's sync until then, so it is followed to its end.
   */
  function stop() {
    cancelCreation(root, kind)
      .then(() => {
        /* A summary found running is let go of here, so its end is heard of now. */
        if (kind === "summary" && runNow.current?.own === false) setUnheard(markOf(kind, key), false);
        change(key, (now) => {
          if (now.run === null || now.run.own) return now;
          return kind === "summary"
            ? { run: null, end: { state: "stopped", told: CANCELLED_TEXT } }
            : { ...now, run: { ...now.run, stopping: true } };
        });
      })
      .catch(() => {});
  }

  return { run, end, start, stop };
}
