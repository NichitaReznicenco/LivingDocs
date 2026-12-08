import { convertFileSrc } from "@tauri-apps/api/core";
import { useEffect, useRef, useState } from "react";

import {
  MediaKind,
  MediaFile,
  MediaState,
  Settings,
  errorMessage,
  generateInfographic,
  generatePodcast,
  generateVideo,
  isCommandError,
  mediaState,
  mediaSupported,
} from "./api";
import { formatElapsed, useElapsedSeconds } from "./elapsed";
import { ImageModal } from "./ImageModal";

/** `resumed`: a generation this window did not start (it was reloaded meanwhile), so its start time is unknown. */
type Run =
  | { state: "idle" }
  | { state: "generating"; kind: MediaKind }
  | { state: "resumed"; kind: MediaKind }
  | { state: "failed"; message: string; notSynced: boolean };

/** The latest media of one kind with the folder and provider it belongs to; a failed run later does not take it away. */
type Kept<T> = { root: string; provider: Settings["provider"]; project: string; item: T };

/** What generating each kind hands back, as the media state reports it once kept. */
type MediaItem = { [K in MediaKind]: NonNullable<MediaState[K]> };

type KeptMedia = { [K in MediaKind]: Kept<MediaItem[K]> | null };

type KindInfo<K extends MediaKind> = {
  button: string;
  running: string;
  usually: string;
  generate: (root: string) => Promise<MediaItem[K]>;
};

const RESUMED_POLL_MS = 3000;
const RFC3339_MINUTE = /^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2})/;

const KINDS: { [K in MediaKind]: KindInfo<K> } = {
  infographic: {
    button: "Инфографика",
    running: "Инфографика генерируется",
    usually: "обычно 2–3 минуты",
    generate: generateInfographic,
  },
  podcast: { button: "Подкаст", running: "Подкаст генерируется", usually: "обычно 10–30 минут", generate: generatePodcast },
  video: { button: "Видео", running: "Видео генерируется", usually: "обычно 5–15 минут", generate: generateVideo },
};

const NOTHING_KEPT: KeptMedia = { infographic: null, podcast: null, video: null };

function withKept<K extends MediaKind>(all: KeptMedia, kind: K, one: Kept<MediaItem[K]> | null): KeptMedia {
  return { ...all, [kind]: one };
}

/** "09.11.2026 22:41", read off the backend's local time as written, whatever the window's time zone. */
function formatMadeAt(madeAt: string): string {
  const parts = RFC3339_MINUTE.exec(madeAt);
  if (parts === null) return madeAt;
  const [, year, month, day, hour, minute] = parts;
  return `${day}.${month}.${year} ${hour}:${minute}`;
}

/** The kept file through the asset protocol; `made_at` keeps a regenerated file from being served from cache. */
function mediaSource(file: MediaFile): string {
  return `${convertFileSrc(file.path)}?v=${encodeURIComponent(file.made_at)}`;
}

/** Asked again on every provider switch; unknown counts as unsupported, so the buttons stay hidden. */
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

function endResumed(current: Run): Run {
  return current.state === "resumed" ? { state: "idle" } : current;
}

function lastSegment(path: string): string {
  return path.split(/[\\/]/).filter(Boolean).pop() ?? path;
}

/** The file name in the caption; the whole path stays one hover away. */
function SavedAs({ path }: { path: string }) {
  return <span title={path}>Сохранено: {lastSegment(path)}</span>;
}

/**
 * Generates the project's media on request only: each run takes minutes and spends quota, so one
 * runs at a time whatever its kind. `blocked` holds generation while the provider choice is still being saved.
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
  const [kept, setKept] = useState<KeptMedia>(NOTHING_KEPT);
  const [zoomed, setZoomed] = useState(false);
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
    function owned<T>(item: T | null): Kept<T> | null {
      return item === null ? null : { root: requestedRoot, provider: lookedUpWith, project: lastSegment(requestedRoot), item };
    }

    function look() {
      mediaState(requestedRoot)
        .then((state) => {
          if (stale()) return;
          setKept({
            infographic: owned(state.infographic),
            podcast: owned(state.podcast),
            video: owned(state.video),
          });
          const running = state.generating;
          resuming = running !== null;
          if (running !== null) {
            setRun((current) => (current.state === "generating" ? current : { state: "resumed", kind: running }));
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

  useEffect(() => setZoomed(false), [provider, requestedRoot]);

  if (!supported) return null;

  async function generate<K extends MediaKind>(kind: K) {
    if (blocked || provider === null) return;
    const requested = requestedRoot;
    const madeWith = provider;
    const owner = { root: requested, provider: madeWith, project: lastSegment(requested) };
    const stillShown = () => target.current.root === requested && target.current.provider === madeWith;
    runsStarted.current += 1;
    setRun({ state: "generating", kind });
    try {
      const item = await KINDS[kind].generate(requested);
      if (stillShown()) setKept((current) => withKept(current, kind, { ...owner, item }));
      setRun({ state: "idle" });
    } catch (failure) {
      setRun({ state: "failed", message: errorMessage(failure), notSynced: isCommandError(failure, "not_synced") });
    }
  }

  const belongsHere = <T,>(kept: Kept<T> | null) =>
    kept !== null && kept.root === requestedRoot && kept.provider === provider ? kept : null;
  const shownImage = belongsHere(kept.infographic);
  const shownPodcast = belongsHere(kept.podcast);
  const shownVideo = belongsHere(kept.video);

  return (
    <section aria-label="Медиа" className="media">
      <h2>Медиа</h2>
      <div className="row">
        {(Object.keys(KINDS) as MediaKind[]).map((kind) => (
          <button
            key={kind}
            type="button"
            onClick={() => void generate(kind)}
            disabled={busy || blocked || requestedRoot === ""}
          >
            {KINDS[kind].button}
          </button>
        ))}
      </div>
      {run.state === "generating" && (
        <p role="status" className="media-wait">
          {KINDS[run.kind].running} — {KINDS[run.kind].usually} · {formatElapsed(elapsed)}
        </p>
      )}
      {run.state === "resumed" && (
        <p role="status" className="media-wait">
          {KINDS[run.kind].running}…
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
      {shownImage && (
        <figure className="media-result">
          <button
            type="button"
            className="media-zoom"
            aria-label="Открыть инфографику крупно"
            title="Открыть крупно"
            onClick={() => setZoomed(true)}
          >
            <img
              src={shownImage.item.data_url}
              alt={`Инфографика проекта ${shownImage.project}`}
              onError={() =>
                setKept((current) => (current.infographic === shownImage ? withKept(current, "infographic", null) : current))
              }
            />
          </button>
          {zoomed && (
            <ImageModal
              src={shownImage.item.data_url}
              alt={`Инфографика проекта ${shownImage.project}`}
              onClose={() => setZoomed(false)}
            />
          )}
          <figcaption>
            <SavedAs path={shownImage.item.path} /> · <span>сделана {formatMadeAt(shownImage.item.made_at)}</span>
          </figcaption>
        </figure>
      )}
      {shownPodcast && (
        <figure className="media-result">
          <audio controls preload="metadata" src={mediaSource(shownPodcast.item)} aria-label={`Подкаст проекта ${shownPodcast.project}`} />
          <figcaption>
            <SavedAs path={shownPodcast.item.path} /> · <span>сделан {formatMadeAt(shownPodcast.item.made_at)}</span>
          </figcaption>
        </figure>
      )}
      {shownVideo && (
        <figure className="media-result">
          <video
            controls
            preload="metadata"
            src={mediaSource(shownVideo.item)}
            aria-label={`Видео проекта ${shownVideo.project}`}
          />
          <figcaption>
            <SavedAs path={shownVideo.item.path} /> · <span>сделано {formatMadeAt(shownVideo.item.made_at)}</span>
          </figcaption>
        </figure>
      )}
    </section>
  );
}
