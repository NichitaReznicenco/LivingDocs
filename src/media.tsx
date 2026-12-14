import type { FeedItem, FeedKind } from "./api";

/** What the media players share: speeds, the time format, stepping, keys, the failure texts and the play icons. */

export const SPEEDS = [1, 1.25, 1.5, 2];

export const speedLabel = (speed: number) => `${String(speed).replace(".", ",")}×`;

export const nextSpeedIndex = (index: number) => (index + 1) % SPEEDS.length;

/** Why the file could not be played: gone from the feed, or still listed but beyond what the window can play. */
export type FailureVerdict = "missing" | "unplayable";

/** The failure told in a player; `what` names what could not be played («видео», «подкаст»). */
export function failureText(verdict: FailureVerdict, what: string): { title: string; detail: string } {
  return verdict === "missing"
    ? { title: "Файл не найден", detail: "Его удалили мимо приложения. Карточка убрана из ленты." }
    : { title: `Не удалось воспроизвести ${what}`, detail: "Файл на месте, но окно не может его воспроизвести." };
}

/**
 * The verdict once the feed has been read again after a failure: a file still listed cannot be played, one no longer
 * listed is gone. A refused read leaves the last items, so the file counts as still there.
 */
export function feedVerdict(items: FeedItem[], kind: FeedKind, path: string): FailureVerdict {
  return items.some((item) => item.kind === kind && item.path === path) ? "unplayable" : "missing";
}

export const STEP_SECONDS = 5;
const SECONDS_PER_MINUTE = 60;
const SECONDS_PER_HOUR = 3600;

/** «m:ss», or «h:mm:ss» from an hour on; what is not yet known reads as 0:00. */
export function clock(seconds: number): string {
  const whole = Number.isFinite(seconds) ? Math.max(0, Math.floor(seconds)) : 0;
  const hours = Math.floor(whole / SECONDS_PER_HOUR);
  const minutes = Math.floor((whole % SECONDS_PER_HOUR) / SECONDS_PER_MINUTE);
  const secs = String(whole % SECONDS_PER_MINUTE).padStart(2, "0");
  return hours > 0 ? `${hours}:${String(minutes).padStart(2, "0")}:${secs}` : `${minutes}:${secs}`;
}

/** The tray icon's tooltip: «LivingDocs · Подкаст 3:12 / 18:42», with «· на паузе» while paused. */
export function trayTooltip({ position, duration, paused }: { position: number; duration: number; paused: boolean }): string {
  return `LivingDocs · Подкаст ${clock(position)} / ${clock(duration)}${paused ? " · на паузе" : ""}`;
}

/** A moment to seek to, held from 0 and, only once the length is known, to the length. */
export function boundedTime(to: number, duration: number): number {
  const from0 = Math.max(0, to);
  return duration > 0 ? Math.min(from0, duration) : from0;
}

/** The element's length, or 0 while it is unknown or endless. */
export function knownDuration(element: HTMLMediaElement | null): number {
  const length = element?.duration ?? 0;
  return Number.isFinite(length) ? length : 0;
}

export function lastSegment(path: string): string {
  return path.split(/[\\/]/).filter(Boolean).pop() ?? path;
}

export type MediaKeys = { toggle: () => void; step: (seconds: number) => void; escape: () => void };

/**
 * A player's keys: Space plays and pauses (not repeated while held), ← → step 5 s, Escape does the player's own thing.
 * Space on a focused button is left to the button.
 */
export function handleMediaKey(event: KeyboardEvent, keys: MediaKeys) {
  if (event.key === " " && event.target instanceof HTMLButtonElement) return;
  if (event.key === "Escape") keys.escape();
  else if (event.key === " ") {
    if (!event.repeat) keys.toggle();
  } else if (event.key === "ArrowRight") keys.step(STEP_SECONDS);
  else if (event.key === "ArrowLeft") keys.step(-STEP_SECONDS);
  else return;
  event.preventDefault();
}

export function PlayIcon({ size }: { size: number }) {
  return (
    <svg aria-hidden="true" width={size} height={size} viewBox="0 0 24 24" fill="currentColor">
      <path d="M8 5v14l11-7z" />
    </svg>
  );
}

export function PauseIcon({ size }: { size: number }) {
  return (
    <svg aria-hidden="true" width={size} height={size} viewBox="0 0 24 24" fill="currentColor">
      <rect x="6" y="5" width="4" height="14" rx="1" />
      <rect x="14" y="5" width="4" height="14" rx="1" />
    </svg>
  );
}
