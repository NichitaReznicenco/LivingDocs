import { KeyboardEvent, useEffect, useLayoutEffect, useRef, useState } from "react";

import type { FeedFolder } from "./api";
import { formatSize } from "./fileSize";

/** A point in the window where a popup is laid; it is moved back inside when it would cross the window's edge. */
export type Spot = { x: number; y: number };

const EDGE_GAP = 4;

/** Where a popup of this size starts so that it stays inside the window. */
function inside(spot: Spot, box: DOMRect): Spot {
  return {
    x: Math.max(EDGE_GAP, Math.min(spot.x, window.innerWidth - box.width - EDGE_GAP)),
    y: Math.max(EDGE_GAP, Math.min(spot.y, window.innerHeight - box.height - EDGE_GAP)),
  };
}

/**
 * Closes a popup on Escape (`back` true: focus goes back to whatever opened it) and on a press outside it (`back`
 * false: the press takes the focus itself); lays it inside the window each time its `content` changes its size.
 * Escape is caught before anything else hears it, so a drawer or a folded pane under the popup stays open.
 */
function usePopup(spot: Spot, onClose: (back: boolean) => void, content?: unknown) {
  const box = useRef<HTMLDivElement>(null);
  const [placed, setPlaced] = useState(spot);
  const close = useRef(onClose);
  close.current = onClose;

  useLayoutEffect(() => {
    if (box.current !== null) setPlaced(inside(spot, box.current.getBoundingClientRect()));
  }, [spot, content]);

  useEffect(() => {
    const onPointer = (event: MouseEvent) => {
      if (!box.current?.contains(event.target as Node)) close.current(false);
    };
    const onKey = (event: globalThis.KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      event.stopImmediatePropagation();
      close.current(true);
    };
    document.addEventListener("mousedown", onPointer);
    window.addEventListener("keydown", onKey, true);
    return () => {
      document.removeEventListener("mousedown", onPointer);
      window.removeEventListener("keydown", onKey, true);
    };
  }, []);

  return { box, style: { left: placed.x, top: placed.y } };
}

/** The window's own menu never opens over a popup: the Menu key sends its `contextmenu` on release. */
const noWindowMenu = (event: { preventDefault: () => void }) => event.preventDefault();

/**
 * The menu of a feed card at `spot`: «Показать в папке», «Переименовать», and «Удалить» when the app may delete it. The
 * first item takes the focus; the arrows, Home and End walk the items; Tab and a choice close it.
 */
export function CardMenu({
  spot,
  deletable,
  onShowFolder,
  onRename,
  onDelete,
  onClose,
}: {
  spot: Spot;
  deletable: boolean;
  onShowFolder: () => void;
  onRename: () => void;
  onDelete: () => void;
  /** `back`: focus goes back to the card, as after Escape or a choice. */
  onClose: (back: boolean) => void;
}) {
  const { box, style } = usePopup(spot, onClose);

  useEffect(() => {
    box.current?.querySelector<HTMLElement>('[role="menuitem"]')?.focus();
  }, [box]);

  function choose(action: () => void) {
    onClose(true);
    action();
  }

  function handleKey(event: KeyboardEvent<HTMLDivElement>) {
    const items = Array.from(event.currentTarget.querySelectorAll<HTMLElement>('[role="menuitem"]'));
    const at = items.indexOf(document.activeElement as HTMLElement);
    const move = (index: number) => {
      event.preventDefault();
      items[(index + items.length) % items.length]?.focus();
    };
    if (event.key === "ArrowDown") move(at + 1);
    else if (event.key === "ArrowUp") move(at - 1);
    else if (event.key === "Home") move(0);
    else if (event.key === "End") move(items.length - 1);
    else if (event.key === "Tab") onClose(false);
  }

  return (
    <div ref={box} role="menu" aria-label="Действия с карточкой" className="chat-menu" style={style} onKeyDown={handleKey} onContextMenu={noWindowMenu}>
      <button type="button" role="menuitem" className="chat-menu-item" onClick={() => choose(onShowFolder)}>
        Показать в папке
      </button>
      <button type="button" role="menuitem" className="chat-menu-item" onClick={() => choose(onRename)}>
        Переименовать
      </button>
      {deletable && (
        <button type="button" role="menuitem" className="chat-menu-item chat-menu-item--danger" onClick={() => choose(onDelete)}>
          Удалить
        </button>
      )}
    </div>
  );
}

/**
 * The folder a feed card's file lies in, by the card: its path and its files with their sizes, `current` marked. Until
 * the folder is read (`folder` null) it says so.
 */
export function FolderPeek({
  spot,
  current,
  folder,
  onClose,
}: {
  spot: Spot;
  current: string;
  folder: FeedFolder | null;
  /** `back`: focus goes back to the card, as after Escape. */
  onClose: (back: boolean) => void;
}) {
  const { box, style } = usePopup(spot, onClose, folder);

  useEffect(() => {
    box.current?.focus();
  }, [box]);

  return (
    <div ref={box} role="dialog" aria-label="Папка" tabIndex={-1} className="feed-folder" style={style} onContextMenu={noWindowMenu}>
      {folder === null ? (
        <p className="feed-folder-path">Читаю папку…</p>
      ) : (
        <>
          <p className="feed-folder-path" title={folder.path}>
            {folder.path}
          </p>
          <ul className="feed-folder-files">
            {folder.files.map((file) => (
              <li key={file.name} className="feed-folder-file" aria-current={file.name === current ? "true" : undefined}>
                <span className="feed-folder-name">{file.name}</span>
                {file.size !== undefined && <span className="feed-folder-size">{formatSize(file.size)}</span>}
              </li>
            ))}
          </ul>
        </>
      )}
    </div>
  );
}
