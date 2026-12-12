import { convertFileSrc } from "@tauri-apps/api/core";
import { Ref, useEffect, useRef, useState } from "react";

import { TrayPodcastAction, hideToTray, onTrayPodcast, trayPodcastState } from "./api";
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
  trayTooltip,
} from "./media";

const JUMP_SECONDS = 15;
const TRAY_REPORT_MS = 3000;

/** The podcast the window plays: its file, the moment its card names, and the notebook it was made in. */
export type PodcastShown = { path: string; when: string; notebook: string };

/** What both views show and do over the one `<audio>`. */
type Playback = {
  paused: boolean;
  position: number;
  duration: number;
  speed: number;
  toggle: () => void;
  seek: (to: number) => void;
  jump: (by: number) => void;
  nextSpeed: () => void;
};

function PodcastIcon({ size }: { size: number }) {
  return (
    <svg aria-hidden="true" width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round">
      <path d="M9 5a3 3 0 0 1 6 0v6a3 3 0 0 1-6 0zM5 10a7 7 0 0 0 14 0M12 17v5" />
    </svg>
  );
}

function Seek({ playback }: { playback: Playback }) {
  return (
    <input
      type="range"
      className="podcast-seek"
      aria-label="Позиция"
      min={0}
      max={playback.duration}
      step="any"
      value={Math.min(playback.position, playback.duration)}
      onChange={(event) => playback.seek(Number(event.currentTarget.value))}
    />
  );
}

/** «−15», play and «+15»; `size` is the play button's icon. */
function Transport({ playback, size, playRef }: { playback: Playback; size: number; playRef?: Ref<HTMLButtonElement> }) {
  const playLabel = playback.paused ? "Играть" : "Пауза";
  return (
    <span className="podcast-transport">
      <button type="button" className="podcast-jump" aria-label="Назад на 15 секунд" onClick={() => playback.jump(-JUMP_SECONDS)}>
        −15
      </button>
      <button ref={playRef} type="button" className="podcast-play" aria-label={playLabel} onClick={playback.toggle}>
        {playback.paused ? <PlayIcon size={size} /> : <PauseIcon size={size} />}
      </button>
      <button type="button" className="podcast-jump" aria-label="Вперёд на 15 секунд" onClick={() => playback.jump(JUMP_SECONDS)}>
        +15
      </button>
    </span>
  );
}

function Speed({ playback }: { playback: Playback }) {
  return (
    <button type="button" className="podcast-speed" aria-label="Скорость" onClick={playback.nextSpeed}>
      {speedLabel(playback.speed)}
    </button>
  );
}

function PodcastDialog({
  podcast,
  playback,
  onCollapse,
  onClose,
  failed,
  verdict,
}: {
  podcast: PodcastShown;
  playback: Playback;
  onCollapse: () => void;
  onClose: () => void;
  /** The file could not be read: only «Закрыть» is left, and Escape closes, as there is nothing to listen to. */
  failed: boolean;
  verdict?: FailureVerdict;
}) {
  const length = playback.duration > 0 ? ` · ${clock(playback.duration)}` : "";
  const playButton = useRef<HTMLButtonElement>(null);
  const closeButton = useRef<HTMLButtonElement>(null);
  const keys = useRef<(event: KeyboardEvent) => void>(() => {});
  keys.current = (event) =>
    failed
      ? event.key === "Escape" && onClose()
      : handleMediaKey(event, { toggle: playback.toggle, step: playback.jump, escape: onCollapse });

  useEffect(() => {
    if (failed) closeButton.current?.focus();
  }, [failed]);

  /** The player takes the focus and the keys while it is shown. */
  useEffect(() => {
    playButton.current?.focus();
    const onKey = (event: KeyboardEvent) => keys.current(event);
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, []);

  return (
    <div
      className="modal-backdrop podcast-backdrop"
      onMouseDown={(event) => event.target === event.currentTarget && (failed ? onClose() : onCollapse())}
    >
      <div role="dialog" aria-modal="true" aria-label="Подкаст" className="modal podcast-player">
        <header className="podcast-head">
          <p className="podcast-title">
            Подкаст · {podcast.when} · <span className="podcast-file">{lastSegment(podcast.path)}</span>
          </p>
          {!failed && (
            <button type="button" className="podcast-head-button" onClick={onCollapse}>
              <svg aria-hidden="true" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
                <path d="M6 9l6 6 6-6" />
              </svg>
              Свернуть
            </button>
          )}
          <button ref={closeButton} type="button" className="podcast-head-button" onClick={onClose}>
            Закрыть
          </button>
        </header>
        {failed ? (
          <div className="podcast-missing" role="status">
            {verdict === undefined ? (
              <p>Проверяю файл…</p>
            ) : (
              <>
                <p className="podcast-missing-title">{failureText(verdict, "подкаст").title}</p>
                <p>{failureText(verdict, "подкаст").detail}</p>
              </>
            )}
          </div>
        ) : (
          <div className="podcast-body">
            <div className="podcast-about">
              <span className="podcast-cover">
                <PodcastIcon size={28} />
              </span>
              <span className="podcast-names">
                <strong className="podcast-name">Аудиообзор проекта</strong>
                <span className="podcast-notebook">
                  Блокнот «{podcast.notebook}»{length}
                </span>
              </span>
            </div>
            <Seek playback={playback} />
            <div className="podcast-times">
              <span>{clock(playback.position)}</span>
              <span>−{clock(Math.max(0, playback.duration - playback.position))}</span>
            </div>
            <div className="podcast-controls">
              <Transport playback={playback} size={22} playRef={playButton} />
              <Speed playback={playback} />
            </div>
          </div>
        )}
        {!failed && <footer className="podcast-foot">Пробел — пауза · ← → — 5 с</footer>}
      </div>
    </div>
  );
}

/** The collapsed player: a bar along the window's bottom; it takes no keys, so Space in the chat stays a space. */
function PodcastBar({
  podcast,
  playback,
  onExpand,
  onClose,
}: {
  podcast: PodcastShown;
  playback: Playback;
  onExpand: () => void;
  onClose: () => void;
}) {
  const about = useRef<HTMLButtonElement>(null);

  /** Collapsing keeps the keyboard's place on the bar instead of dropping it on the page. */
  useEffect(() => about.current?.focus(), []);

  return (
    <section aria-label="Сейчас играет" className="podcast-bar">
      <button ref={about} type="button" className="podcast-bar-about" title="Развернуть плеер" onClick={onExpand}>
        <span className="podcast-cover podcast-cover--small">
          <PodcastIcon size={20} />
        </span>
        <span className="podcast-names">
          <strong className="podcast-bar-name">Аудиообзор проекта</strong>
          <span className="podcast-bar-sub">Подкаст · {podcast.when}</span>
        </span>
      </button>
      <span className="podcast-bar-middle">
        <Transport playback={playback} size={14} />
        <span className="podcast-bar-track">
          <span>{clock(playback.position)}</span>
          <Seek playback={playback} />
          <span>{clock(playback.duration)}</span>
        </span>
      </span>
      <span className="podcast-bar-end">
        <Speed playback={playback} />
        <button type="button" className="podcast-bar-icon" aria-label="Развернуть плеер" title="Развернуть плеер" onClick={onExpand}>
          <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
            <path d="M6 15l6-6 6 6" />
          </svg>
        </button>
        <button
          type="button"
          className="podcast-bar-icon"
          aria-label="В трей"
          title="Свернуть окно в трей"
          onClick={() => void hideToTray({ tooltip: trayTooltip(playback), paused: playback.paused }).catch(() => {})}
        >
          <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round">
            <path d="M3 5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2zM3 17h18M8 7l6 6M14 8v5h-5" />
          </svg>
        </button>
        <button type="button" className="podcast-bar-icon podcast-bar-close" aria-label="Закрыть плеер" title="Закрыть плеер" onClick={onClose}>
          ×
        </button>
      </span>
    </section>
  );
}

/**
 * The window's podcast player: one `<audio>` without native controls for as long as the podcast is open, shown as a
 * modal player or, collapsed, as a bar along the window's bottom. Both views sit beside the element, so going from one
 * to the other never recreates it and the sound goes on.
 */
export function PodcastPlayer({
  podcast,
  expanded,
  onExpand,
  onCollapse,
  onClose,
  onPlayingChange,
  onFailed,
  verdict,
}: {
  podcast: PodcastShown;
  expanded: boolean;
  onExpand: () => void;
  onCollapse: () => void;
  onClose: () => void;
  onPlayingChange?: (playing: boolean) => void;
  onFailed?: () => void;
  verdict?: FailureVerdict;
}) {
  const audio = useRef<HTMLAudioElement>(null);
  const [position, setPosition] = useState(0);
  const [duration, setDuration] = useState(0);
  const [paused, setPaused] = useState(true);
  const [speedIndex, setSpeedIndex] = useState(0);
  const [failed, setFailed] = useState(false);
  /**
   * Where the focus was when the podcast opened (its card), read while rendering: the views' effects run before this
   * component's own and would have moved it already.
   */
  const [opener] = useState(() => document.activeElement as HTMLElement | null);

  /**
   * Another podcast or another project takes the player away: the sound stops with it, not when the page lets go. The
   * focus goes back to the card, if it is still on the page.
   */
  useEffect(() => {
    const element = audio.current;
    return () => {
      element?.pause();
      if (opener?.isConnected) opener.focus();
    };
  }, [opener]);

  function toggle() {
    const element = audio.current;
    if (element === null) return;
    if (paused) element.play().catch(() => {});
    else element.pause();
  }

  function seek(to: number) {
    const element = audio.current;
    if (element === null) return;
    const bounded = boundedTime(to, duration);
    element.currentTime = bounded;
    setPosition(bounded);
  }

  function nextSpeed() {
    const next = nextSpeedIndex(speedIndex);
    setSpeedIndex(next);
    if (audio.current !== null) audio.current.playbackRate = SPEEDS[next];
  }

  function told(nowPaused: boolean) {
    setPaused(nowPaused);
    onPlayingChange?.(!nowPaused);
    tellTray.current(nowPaused);
  }

  /**
   * How the podcast stands, for the tray icon's tooltip and menu: on each pause change and every few seconds while it
   * plays. The app drops it while the window is not in the tray, so the window need not know where it is.
   */
  const tellTray = useRef<(nowPaused: boolean) => void>(() => {});
  tellTray.current = (nowPaused) => {
    const at = audio.current?.currentTime ?? position;
    void trayPodcastState({ tooltip: trayTooltip({ position: at, duration, paused: nowPaused }), paused: nowPaused }).catch(() => {});
  };

  useEffect(() => {
    if (paused) return;
    const report = setInterval(() => tellTray.current(false), TRAY_REPORT_MS);
    return () => clearInterval(report);
  }, [paused]);

  /** A 404 and an unplayable file look alike to `<audio>`, so whether the file is gone is left to the window. */
  function fail() {
    if (failed) return;
    setFailed(true);
    told(true);
    onFailed?.();
  }

  /** Closing stops the sound here, not only by unmounting: the window may keep the player a moment longer. */
  function stop() {
    audio.current?.pause();
    onClose();
  }

  const readDuration = () => setDuration(knownDuration(audio.current));
  const jump = (by: number) => seek((audio.current?.currentTime ?? 0) + by);

  const trayAsks = useRef<(action: TrayPodcastAction) => void>(() => {});
  trayAsks.current = (action) => (action === "toggle" ? toggle() : jump(action === "forward" ? JUMP_SECONDS : -JUMP_SECONDS));

  /** The tray's menu drives this player while it is open; a listener that resolves after closing is let go at once. */
  useEffect(() => {
    let closed = false;
    let stopHearing: (() => void) | null = null;
    onTrayPodcast((action) => trayAsks.current(action))
      .then((stop) => {
        if (closed) stop();
        else stopHearing = stop;
      })
      .catch(() => {});
    return () => {
      closed = true;
      stopHearing?.();
    };
  }, []);
  const playback: Playback = { paused, position, duration, speed: SPEEDS[speedIndex], toggle, seek, jump, nextSpeed };

  return (
    <>
      <audio
        ref={audio}
        preload="metadata"
        src={convertFileSrc(podcast.path)}
        onPlay={() => told(false)}
        onPause={() => told(true)}
        onLoadedMetadata={readDuration}
        onDurationChange={readDuration}
        onTimeUpdate={(event) => setPosition(event.currentTarget.currentTime)}
        onError={fail}
      />
      {expanded || failed ? (
        <PodcastDialog podcast={podcast} playback={playback} onCollapse={onCollapse} onClose={stop} failed={failed} verdict={verdict} />
      ) : (
        <PodcastBar podcast={podcast} playback={playback} onExpand={onExpand} onClose={stop} />
      )}
    </>
  );
}
