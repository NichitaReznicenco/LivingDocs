import { useEffect, useState } from "react";

const SECOND_MS = 1000;
const SECONDS_PER_MINUTE = 60;

/** "1:05" */
export function formatElapsed(seconds: number): string {
  const minutes = Math.floor(seconds / SECONDS_PER_MINUTE);
  return `${minutes}:${String(seconds % SECONDS_PER_MINUTE).padStart(2, "0")}`;
}

/** Whole seconds since `startedAt` (a `Date.now()` moment), ticking each second; null when the start is unknown. */
export function useSecondsSince(startedAt: number | null): number | null {
  const [now, setNow] = useState(() => Date.now());

  useEffect(() => {
    if (startedAt === null) return;
    setNow(Date.now());
    const timer = setInterval(() => setNow(Date.now()), SECOND_MS);
    return () => clearInterval(timer);
  }, [startedAt]);

  return startedAt === null ? null : Math.max(0, Math.floor((now - startedAt) / SECOND_MS));
}

/** Seconds since `running` turned true; back to zero when it turns false. */
export function useElapsedSeconds(running: boolean): number {
  const [seconds, setSeconds] = useState(0);

  useEffect(() => {
    setSeconds(0);
    if (!running) return;
    const timer = setInterval(() => setSeconds((current) => current + 1), SECOND_MS);
    return () => clearInterval(timer);
  }, [running]);

  return seconds;
}
