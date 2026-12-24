import { useRef, useState } from "react";

import { DocumentView, errorMessage } from "./api";
import { DocumentModal, Opened } from "./DocumentModal";

/**
 * A file asked to be shown: titled `title` until `read` tells it, `cited` the citation it is opened from. `root` is given
 * for a file of the project, which may be edited and whose problems are shown too.
 */
export type FileRequest = { title: string; cited: string | null; root?: string; read: () => Promise<DocumentView> };

/** The window a file is opened in: one at a time, a reply to an earlier opening dropped. */
export function useFileWindow() {
  const [opened, setOpened] = useState<Opened | null>(null);
  const openings = useRef(0);

  async function open({ title, cited, root, read }: FileRequest) {
    const opening = ++openings.current;
    const tell = (next: Opened) => {
      if (opening === openings.current) setOpened(next);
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
    setOpened(null);
  }

  return {
    open: (request: FileRequest) => void open(request),
    isOpen: opened !== null,
    fileWindow: opened && <DocumentModal opened={opened} onClose={close} />,
  };
}
