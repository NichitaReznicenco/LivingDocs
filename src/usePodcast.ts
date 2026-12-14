import { useCallback, useEffect, useState } from "react";

import { projectFeed } from "./api";
import { FailureVerdict, feedVerdict } from "./media";
import type { PodcastShown } from "./PodcastPlayer";

/** The podcast open in the window, how it is shown, whether it plays, and what is known of its file once it failed. */
export type OpenPodcast = {
  shown: PodcastShown;
  expanded: boolean;
  playing: boolean;
  /** Undefined while the file is fine or still being checked. */
  verdict?: FailureVerdict;
};

/**
 * The window's podcast: one at a time, kept over chats, tabs and the folded feed, and let go with the project. A
 * podcast clicked again is shown again where it plays; another one takes its place. A file that cannot be read makes
 * the feed read itself again (`onFeedStale`) while the window asks the feed itself whether the file is still there.
 */
export function usePodcast(project: string, notebook: string, onFeedStale: () => void) {
  const [opened, setOpened] = useState<OpenPodcast | null>(null);

  useEffect(() => setOpened(null), [project]);

  const open = useCallback(
    ({ path, when }: { path: string; when: string }) =>
      setOpened((current) =>
        current !== null && current.shown.path === path
          ? { ...current, expanded: true }
          : { shown: { path, when, notebook }, expanded: true, playing: false },
      ),
    [notebook],
  );

  const update = useCallback(
    (path: string, change: (current: OpenPodcast) => OpenPodcast) =>
      setOpened((current) => (current !== null && current.shown.path === path ? change(current) : current)),
    [],
  );

  const failed = useCallback(
    (path: string) => {
      update(path, (current) => ({ ...current, expanded: true, playing: false }));
      onFeedStale();
      projectFeed(project)
        .then((items) => feedVerdict(items, "podcast", path))
        .catch((): FailureVerdict => "unplayable")
        .then((verdict) => update(path, (current) => ({ ...current, verdict })));
    },
    [project, onFeedStale, update],
  );

  return {
    opened,
    open,
    expand: (path: string) => update(path, (current) => ({ ...current, expanded: true })),
    collapse: (path: string) => update(path, (current) => ({ ...current, expanded: false })),
    close: () => setOpened(null),
    /** A podcast deleted from the feed is let go if it is the one open. */
    forget: (path: string) => setOpened((current) => (current !== null && current.shown.path === path ? null : current)),
    /** A podcast renamed in the feed stays open on its new file, which the player takes up from the start. */
    rename: (from: string, to: string) =>
      update(from, (current) => ({ ...current, shown: { ...current.shown, path: to }, playing: false, verdict: undefined })),
    playingChanged: (path: string, playing: boolean) => update(path, (current) => ({ ...current, playing })),
    failed,
    playingPath: opened !== null && opened.playing ? opened.shown.path : null,
  };
}
