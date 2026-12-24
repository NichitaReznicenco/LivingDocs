import { useRef, useState } from "react";

import { DocumentView, errorMessage } from "./api";
import { DocumentModal, Leaving, Opened } from "./DocumentModal";

/**
 * A file asked to be shown: titled `title` until `read` tells it, `cited` the citation it is opened from. `root` is given
 * for a file of the project, which may be edited and whose problems are shown too.
 */
export type FileRequest = { title: string; cited: string | null; root?: string; read: () => Promise<DocumentView> };

/**
 * The window a file is opened in: one at a time, a reply to an earlier opening dropped. Another file takes the place of
 * one with edits not saved only once the person has saved them or let them go, and in a window made anew: nothing of one
 * file is left there for the other.
 */
export function useFileWindow() {
  const [shown, setShown] = useState<{ opening: number; opened: Opened } | null>(null);
  const openings = useRef(0);
  const leaving = useRef<Leaving>(null);

  async function show({ title, cited, root, read }: FileRequest) {
    const opening = ++openings.current;
    const tell = (opened: Opened) => {
      if (opening === openings.current) setShown({ opening, opened });
    };
    tell({ state: "loading", title, cited });
    try {
      tell({ state: "shown", view: await read(), cited, root });
    } catch (failure) {
      tell({ state: "failed", title, message: errorMessage(failure) });
    }
  }

  function close() {
    openings.current++;
    setShown(null);
  }

  return {
    open: (request: FileRequest) => {
      const go = () => void show(request);
      if (leaving.current === null) go();
      else leaving.current(go);
    },
    isOpen: shown !== null,
    fileWindow: shown && <DocumentModal key={shown.opening} opened={shown.opened} onClose={close} leaving={leaving} />,
  };
}
