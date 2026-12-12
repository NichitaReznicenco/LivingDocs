import { convertFileSrc } from "@tauri-apps/api/core";
import { useEffect, useRef, useState } from "react";

const SPEEDS = [1, 1.25, 1.5, 2];
const speedLabel = (speed: number) => `${String(speed).replace(".", ",")}×`;

/** Why the file could not be played: gone from the feed, or still listed but beyond what the window can show. */
export type FailureVerdict = "missing" | "unplayable";

const FAILURE_TEXT: Record<FailureVerdict, { title: string; detail: string }> = {
  missing: { title: "Файл не найден", detail: "Его удалили мимо приложения. Карточка убрана из ленты." },
  unplayable: { title: "Не удалось воспроизвести видео", detail: "Файл на месте, но окно не может его показать." },
};

const STEP_SECONDS = 5;
const SECONDS_PER_MINUTE = 60;
const SECONDS_PER_HOUR = 3600;

/** «m:ss», or «h:mm:ss» from an hour on; what is not yet known reads as 0:00. */
function clock(seconds: number): string {
  const whole = Number.isFinite(seconds) ? Math.max(0, Math.floor(seconds)) : 0;
  const hours = Math.floor(whole / SECONDS_PER_HOUR);
  const minutes = Math.floor((whole % SECONDS_PER_HOUR) / SECONDS_PER_MINUTE);
  const secs = String(whole % SECONDS_PER_MINUTE).padStart(2, "0");
  return hours > 0 ? `${hours}:${String(minutes).padStart(2, "0")}:${secs}` : `${minutes}:${secs}`;
}

function lastSegment(path: string): string {
  return path.split(/[\\/]/).filter(Boolean).pop() ?? path;
}

function PlayIcon({ size }: { size: number }) {
  return (
    <svg aria-hidden="true" width={size} height={size} viewBox="0 0 24 24" fill="currentColor">
      <path d="M8 5v14l11-7z" />
    </svg>
  );
}

function PauseIcon({ size }: { size: number }) {
  return (
    <svg aria-hidden="true" width={size} height={size} viewBox="0 0 24 24" fill="currentColor">
      <rect x="6" y="5" width="4" height="14" rx="1" />
      <rect x="14" y="5" width="4" height="14" rx="1" />
    </svg>
  );
}

/**
 * The dark «cinema» player of a video from the feed: its own controls over a `<video>` without native ones. Whether it
 * plays is told by the element's play and pause events, so a refused `play()` leaves it paused.
 */
export function VideoPlayer({
  path,
  when,
  onClose,
  onFailed,
  verdict,
}: {
  path: string;
  when: string;
  onClose: () => void;
  /** Heard once the file cannot be read, so the feed reads itself again and tells whether the file is still there. */
  onFailed?: () => void;
  /** What the feed found after `onFailed`; until told, the player says it is checking. */
  verdict?: FailureVerdict;
}) {
  const video = useRef<HTMLVideoElement>(null);
  const frame = useRef<HTMLButtonElement>(null);
  const stage = useRef<HTMLDivElement>(null);
  const [paused, setPaused] = useState(true);
  const [speedIndex, setSpeedIndex] = useState(0);
  const [position, setPosition] = useState(0);
  const [duration, setDuration] = useState(0);
  const [failed, setFailed] = useState(false);
  const closeButton = useRef<HTMLButtonElement>(null);
  const playLabel = paused ? "Играть" : "Пауза";

  const keys = useRef<(event: KeyboardEvent) => void>(() => {});
  /** Space on a focused button is left to the button: the frame and play toggle anyway, the others do their own job. */
  keys.current = (event) => {
    if (event.key === " " && event.target instanceof HTMLButtonElement) return;
    if (event.key === "Escape") onClose();
    else if (event.key === " ") {
      if (!event.repeat) toggle();
    } else if (event.key === "ArrowRight") seek((video.current?.currentTime ?? 0) + STEP_SECONDS);
    else if (event.key === "ArrowLeft") seek((video.current?.currentTime ?? 0) - STEP_SECONDS);
    else return;
    event.preventDefault();
  };

  useEffect(() => {
    const returnTo = document.activeElement as HTMLElement | null;
    frame.current?.focus();
    const onKey = (event: KeyboardEvent) => keys.current(event);
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("keydown", onKey);
      returnTo?.focus?.();
    };
  }, []);

  function toggle() {
    const element = video.current;
    if (element === null) return;
    if (paused) element.play().catch(() => {});
    else element.pause();
  }

  function seek(to: number) {
    const element = video.current;
    if (element === null) return;
    const from0 = Math.max(0, to);
    const bounded = duration > 0 ? Math.min(from0, duration) : from0;
    element.currentTime = bounded;
    setPosition(bounded);
  }

  function readDuration() {
    const length = video.current?.duration ?? 0;
    setDuration(Number.isFinite(length) ? length : 0);
  }

  /** A 404 and an unplayable codec look alike to `<video>`, so whether the file is gone is left to the feed. */
  function fail() {
    if (failed) return;
    setFailed(true);
    closeButton.current?.focus();
    onFailed?.();
  }

  function toggleFullscreen() {
    if (document.fullscreenElement) void document.exitFullscreen().catch(() => {});
    else void stage.current?.requestFullscreen().catch(() => {});
  }

  function nextSpeed() {
    const next = (speedIndex + 1) % SPEEDS.length;
    setSpeedIndex(next);
    if (video.current !== null) video.current.playbackRate = SPEEDS[next];
  }

  return (
    <div className="modal-backdrop video-backdrop" onMouseDown={(event) => event.target === event.currentTarget && onClose()}>
      <div role="dialog" aria-modal="true" aria-label="Видео" className="modal video-player">
        <header className="video-head">
          <p className="video-title">
            Видео · {when} · <span className="video-file">{lastSegment(path)}</span>
          </p>
          <button ref={closeButton} type="button" className="video-close" onClick={onClose}>
            Закрыть
          </button>
        </header>
        {failed ? (
          <div className="video-missing" role="status">
            {verdict === undefined ? (
              <p>Проверяю файл…</p>
            ) : (
              <>
                <p className="video-missing-title">{FAILURE_TEXT[verdict].title}</p>
                <p>{FAILURE_TEXT[verdict].detail}</p>
              </>
            )}
          </div>
        ) : (
          <div ref={stage} className="video-stage">
            <button ref={frame} type="button" className="video-frame" aria-label={playLabel} onClick={toggle}>
              <video
                ref={video}
                preload="metadata"
                src={convertFileSrc(path)}
                onPlay={() => setPaused(false)}
                onPause={() => setPaused(true)}
                onLoadedMetadata={readDuration}
                onDurationChange={readDuration}
                onTimeUpdate={(event) => setPosition(event.currentTarget.currentTime)}
                onError={fail}
              />
              {paused && (
                <span className="video-paused">
                  <span className="video-paused-icon">
                    <PlayIcon size={26} />
                  </span>
                </span>
              )}
            </button>
            <div className="video-controls">
              <button type="button" className="video-play" aria-label={playLabel} onClick={toggle}>
                {paused ? <PlayIcon size={14} /> : <PauseIcon size={14} />}
              </button>
              <span className="video-time">
                {clock(position)} / {clock(duration)}
              </span>
              <input
                type="range"
                className="video-seek"
                aria-label="Позиция"
                min={0}
                max={duration}
                step="any"
                value={Math.min(position, duration)}
                onChange={(event) => seek(Number(event.currentTarget.value))}
              />
              <button type="button" className="video-speed" aria-label="Скорость" onClick={nextSpeed}>
                {speedLabel(SPEEDS[speedIndex])}
              </button>
              <button type="button" className="video-fullscreen" aria-label="Во весь экран" onClick={toggleFullscreen}>
                <svg
                  aria-hidden="true"
                  width="16"
                  height="16"
                  viewBox="0 0 24 24"
                  fill="none"
                  stroke="currentColor"
                  strokeWidth="1.9"
                  strokeLinecap="round"
                  strokeLinejoin="round"
                >
                  <path d="M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5" />
                </svg>
              </button>
            </div>
          </div>
        )}
      </div>
    </div>
  );
}
