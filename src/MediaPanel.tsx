import { useEffect, useRef, useState } from "react";

import {
  InfographicImage,
  Settings,
  errorMessage,
  generateInfographic,
  isCommandError,
  mediaState,
  mediaSupported,
} from "./api";

/** `resumed`: a generation this window did not start (it was reloaded meanwhile), so its start time is unknown. */
type Run =
  | { state: "idle" }
  | { state: "generating" }
  | { state: "resumed" }
  | { state: "failed"; message: string; notSynced: boolean };

/** The latest image with the folder and provider it belongs to; a failed run later does not take it away. */
type Kept = { root: string; provider: Settings["provider"]; project: string; image: InfographicImage };

const SECOND_MS = 1000;
const RESUMED_POLL_MS = 3000;
const RFC3339_MINUTE = /^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2})/;

/** "09.11.2026 22:41", read off the backend's local time as written, whatever the window's time zone. */
function formatMadeAt(madeAt: string): string {
  const parts = RFC3339_MINUTE.exec(madeAt);
  if (parts === null) return madeAt;
  const [, year, month, day, hour, minute] = parts;
  return `${day}.${month}.${year} ${hour}:${minute}`;
}

/** "1:05" */
function formatElapsed(seconds: number): string {
  const minutes = Math.floor(seconds / 60);
  return `${minutes}:${String(seconds % 60).padStart(2, "0")}`;
}

/** Asked again on every provider switch; unknown counts as unsupported, so the button stays hidden. */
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

/** Seconds since `running` turned true; back to zero when it turns false. */
function useElapsedSeconds(running: boolean): number {
  const [seconds, setSeconds] = useState(0);

  useEffect(() => {
    setSeconds(0);
    if (!running) return;
    const timer = setInterval(() => setSeconds((current) => current + 1), SECOND_MS);
    return () => clearInterval(timer);
  }, [running]);

  return seconds;
}

function endResumed(current: Run): Run {
  return current.state === "resumed" ? { state: "idle" } : current;
}

function folderName(root: string): string {
  return root.split(/[\\/]/).filter(Boolean).pop() ?? root;
}

/**
 * Generates the project's infographic on request only: each run takes minutes and spends quota.
 * `blocked` holds generation while the provider choice is still being saved.
 */
export function MediaPanel({
  root,
  provider,
  blocked = false,
}: {
  root: string;
  provider: Settings["provider"] | null;
  blocked?: boolean;
}) {
  const supported = useMediaSupported(provider);
  const [run, setRun] = useState<Run>({ state: "idle" });
  const [kept, setKept] = useState<Kept | null>(null);
  const runsStarted = useRef(0);
  const target = useRef({ root: "", provider });
  const generating = run.state === "generating";
  const busy = generating || run.state === "resumed";
  const elapsed = useElapsedSeconds(generating);
  const requestedRoot = root.trim();
  target.current = { root: requestedRoot, provider };

  useEffect(() => {
    if (!supported || provider === null || requestedRoot === "") {
      setRun(endResumed);
      return;
    }
    const lookedUpWith = provider;
    const runsAtStart = runsStarted.current;
    let cancelled = false;
    let resuming = false;
    let poll: ReturnType<typeof setTimeout> | undefined;
    const stale = () => cancelled || runsStarted.current !== runsAtStart;

    function look() {
      mediaState(requestedRoot)
        .then((state) => {
          if (stale()) return;
          setKept(
            state.infographic === null
              ? null
              : { root: requestedRoot, provider: lookedUpWith, project: folderName(requestedRoot), image: state.infographic },
          );
          resuming = state.generating !== null;
          if (resuming) {
            setRun((current) => (current.state === "generating" ? current : { state: "resumed" }));
            poll = setTimeout(look, RESUMED_POLL_MS);
          } else {
            setRun(endResumed);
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

  if (!supported) return null;

  async function generate() {
    if (blocked || provider === null) return;
    const requested = requestedRoot;
    const madeWith = provider;
    runsStarted.current += 1;
    setRun({ state: "generating" });
    try {
      const image = await generateInfographic(requested);
      const stillShown = target.current.root === requested && target.current.provider === madeWith;
      if (stillShown) setKept({ root: requested, provider: madeWith, project: folderName(requested), image });
      setRun({ state: "idle" });
    } catch (failure) {
      setRun({ state: "failed", message: errorMessage(failure), notSynced: isCommandError(failure, "not_synced") });
    }
  }

  const shown = kept !== null && kept.root === requestedRoot && kept.provider === provider ? kept : null;

  return (
    <section aria-label="Инфографика" className="infographic">
      <h2>Медиа</h2>
      <div className="row">
        <button type="button" onClick={() => void generate()} disabled={busy || blocked || requestedRoot === ""}>
          Инфографика
        </button>
      </div>
      {generating && (
        <p role="status" className="infographic-wait">
          Инфографика генерируется — обычно 2–3 минуты · {formatElapsed(elapsed)}
        </p>
      )}
      {run.state === "resumed" && (
        <p role="status" className="infographic-wait">
          Инфографика генерируется…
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
      {shown && (
        <figure className="infographic-result">
          <img
            src={shown.image.data_url}
            alt={`Инфографика проекта ${shown.project}`}
            onError={() => setKept((current) => (current === shown ? null : current))}
          />
          <figcaption>
            <span>Сохранено: {shown.image.path}</span> · <span>сделана {formatMadeAt(shown.image.made_at)}</span>
          </figcaption>
        </figure>
      )}
    </section>
  );
}
