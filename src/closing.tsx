import { createContext, ReactNode, useCallback, useEffect, useMemo, useState } from "react";
import { createPortal } from "react-dom";

import { closeApp, onAppClosing, showWindow } from "./api";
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

/**
 * Asks before the app closes, by its cross or from the tray, while something typed in it is not saved: in `documents`, the
 * tabs, or in a window that tells of itself through the context. With nothing to save the closing is not heard at all, so
 * the app closes as it would without this, whatever the window is busy with. `question` is to be drawn once.
 */
export function useClosing(documents: Unsaved[]): { context: { asked: boolean; keep: (unsaved: Unsaved) => () => void }; question: ReactNode } {
  const [windows, setWindows] = useState<ReadonlySet<Unsaved>>(() => new Set());
  const [asking, setAsking] = useState(false);
  const [saving, setSaving] = useState(false);
  const unsaved = [...documents, ...windows];
  const any = unsaved.length > 0;
  const asked = asking && any;

  const keep = useCallback((one: Unsaved) => {
    setWindows((before) => new Set(before).add(one));
    return () => setWindows((before) => new Set([...before].filter((other) => other !== one)));
  }, []);

  useEffect(() => {
    if (!any) return setAsking(false);
    const hearing = onAppClosing(() => {
      setAsking(true);
      /* It may be asked from the tray, or from the taskbar while minimized. */
      showWindow().catch(() => {});
    });
    hearing.catch(() => {});
    return () => void hearing.then((stop) => stop()).catch(() => {});
  }, [any]);

  /** One that does not save tells why where it is typed in, and the app stays. */
  async function saveAndClose() {
    setSaving(true);
    try {
      for (const { save } of unsaved) {
        if (!(await save())) return setAsking(false);
      }
      await closeApp();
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
          safe={{ label: "Сохранить", onChoose: () => void saveAndClose() }}
          busy={saving}
          onConfirm={() => void closeApp()}
          onCancel={() => setAsking(false)}
        />
      </div>,
      document.body,
    );
  return { context, question };
}
