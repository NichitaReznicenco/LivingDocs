import { convertFileSrc } from "@tauri-apps/api/core";
import { useEffect, useRef, useState } from "react";

import {
  FailureVerdict,
  PauseIcon,
  PlayIcon,
  SPEEDS,
  boundedTime,
  clock,
  failureText,
  handleMediaKey,
  knownDuration,
  lastSegment,
  nextSpeedIndex,
  speedLabel,
} from "./media";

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
  keys.current = (event) =>
    handleMediaKey(event, { toggle, step: (by) => seek((video.current?.currentTime ?? 0) + by), escape: onClose });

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
    const bounded = boundedTime(to, duration);
    element.currentTime = bounded;
    setPosition(bounded);
  }

  function readDuration() {
    setDuration(knownDuration(video.current));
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
    const next = nextSpeedIndex(speedIndex);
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
                <p className="video-missing-title">{failureText(verdict, "видео").title}</p>
                <p>{failureText(verdict, "видео").detail}</p>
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
