import { createContext, ReactNode, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";

import { closeApp, onAppClosing, reloadWindow, showWindow } from "./api";
import { ConfirmDialog } from "./ConfirmDialog";

/** A file with edits not saved, and its own save: true once they are on disk. */
export type Unsaved = { path: string; save: () => Promise<boolean> };

/**
 * Where a window a file is typed in tells of edits not saved, so the app asks before it closes: `keep` until what it gives
 * back is called. `asked` while the app asks: it does so over every window, whose own questions and keys wait.
 */
export const UnsavedContext = createContext<{ asked: boolean; keep: (unsaved: Unsaved) => () => void }>({
  asked: false,
  keep: () => () => {},
});

const lastSegment = (path: string) => path.slice(path.lastIndexOf("/") + 1);

function told(unsaved: Unsaved[]): string {
  const names = [...new Set(unsaved.map(({ path }) => lastSegment(path)))];
  return names.length === 1 ? `В ${names[0]} есть несохранённые правки.` : `Несохранённые правки в ${names.join(", ")}.`;
}

/** F5 and Ctrl+R, with Ctrl or Shift too: the browser under the window loads its page anew by them. */
const reloads = (event: KeyboardEvent) =>
  !event.altKey && (event.key === "F5" || (event.ctrlKey && (event.code === "KeyR" || event.key.toLowerCase() === "r")));

/**
 * Asks before the app closes, by its cross or from the tray, or its page loads anew, by F5 or Ctrl+R, while something typed
 * in it is not saved: in `documents`, the tabs, or in a window that tells of itself through the context. With nothing to
 * save neither is heard at all, so the app goes on as it would without this, whatever the window is busy with. A reload the
 * page hears of only when it begins, by «Обновить» of the browser's menu, is held by the browser's own question.
 * `question` is to be drawn once.
 */
export function useClosing(documents: Unsaved[]): { context: { asked: boolean; keep: (unsaved: Unsaved) => () => void }; question: ReactNode } {
  const [windows, setWindows] = useState<ReadonlySet<Unsaved>>(() => new Set());
  /** What was asked for and waits for the answer. */
  const [asking, setAsking] = useState<"close" | "reload" | null>(null);
  const [saving, setSaving] = useState(false);
  /** Answered: the page goes, so nothing holds it any more. */
  const going = useRef(false);
  const unsaved = [...documents, ...windows];
  const any = unsaved.length > 0;
  const asked = asking !== null && any;

  const keep = useCallback((one: Unsaved) => {
    setWindows((before) => new Set(before).add(one));
    return () => setWindows((before) => new Set([...before].filter((other) => other !== one)));
  }, []);

  useEffect(() => {
    if (!any) return setAsking(null);
    const hearing = onAppClosing(() => {
      setAsking("close");
      /* It may be asked from the tray, or from the taskbar while minimized. */
      showWindow().catch(() => {});
    });
    hearing.catch(() => {});
    const onKey = (event: KeyboardEvent) => {
      if (!reloads(event)) return;
      event.preventDefault();
      setAsking((before) => before ?? "reload");
    };
    const onLeaving = (event: BeforeUnloadEvent) => {
      if (!going.current) event.preventDefault();
    };
    window.addEventListener("keydown", onKey, true);
    window.addEventListener("beforeunload", onLeaving);
    return () => {
      window.removeEventListener("keydown", onKey, true);
      window.removeEventListener("beforeunload", onLeaving);
      void hearing.then((stop) => stop()).catch(() => {});
    };
  }, [any]);

  async function go() {
    if (asking === "close") return closeApp();
    going.current = true;
    reloadWindow();
  }

  /** One that does not save tells why where it is typed in, and the app stays. */
  async function saveAndGo() {
    setSaving(true);
    try {
      for (const { save } of unsaved) {
        if (!(await save())) return setAsking(null);
      }
      await go();
    } finally {
      setSaving(false);
    }
  }

  const context = useMemo(() => ({ asked, keep }), [asked, keep]);
  const question =
    asked &&
    createPortal(
      <div className="closing-question">
        <ConfirmDialog
          title="Сохранить правки?"
          message={told(unsaved)}
          confirmLabel="Не сохранять"
          cancelLabel="Вернуться"
          safe={{ label: "Сохранить", onChoose: () => void saveAndGo() }}
          busy={saving}
          onConfirm={() => void go()}
          onCancel={() => setAsking(null)}
        />
      </div>,
      document.body,
    );
  return { context, question };
}
