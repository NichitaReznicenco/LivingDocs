import { useEffect, useLayoutEffect, useState } from "react";

import type { Theme } from "./api";

export type VisibleTheme = "light" | "dark";

const DARK_QUERY = "(prefers-color-scheme: dark)";

function systemDark(): boolean {
  return typeof window.matchMedia === "function" && window.matchMedia(DARK_QUERY).matches;
}

/**
 * Shows the theme on the document root as `data-theme="light|dark"` and returns it. `system` (and null, while settings
 * are still being read) follows the OS colour scheme, also when it changes.
 */
export function useVisibleTheme(theme: Theme | null): VisibleTheme {
  const [dark, setDark] = useState(systemDark);

  useEffect(() => {
    if (typeof window.matchMedia !== "function") return;
    const query = window.matchMedia(DARK_QUERY);
    const onChange = (event: { matches: boolean }) => setDark(event.matches);
    setDark(query.matches);
    query.addEventListener("change", onChange);
    return () => query.removeEventListener("change", onChange);
  }, []);

  const visible: VisibleTheme = theme === "light" || theme === "dark" ? theme : dark ? "dark" : "light";

  useLayoutEffect(() => {
    document.documentElement.dataset.theme = visible;
  }, [visible]);

  return visible;
}
