import { useEffect, useRef, useState } from "react";

import { errorMessage, openCreated } from "./api";
import { ActionIcon } from "./ActionTile";
import { MarkdownText } from "./MarkdownText";

/** What a fresh read of the feed says of a summary whose file could not be read: still listed, or gone. */
export type SummaryVerdict = "listed" | "missing";

type Shown = { state: "loading" } | { state: "shown"; text: string } | { state: "failed"; message: string };

const TITLE = "Сводка";
const MISSING = "Файл сводки не найден";

/**
 * A summary's file in a panel over the feed, beside the open chat, which it leaves as it is. `when` is the summary's
 * moment as the feed words it; `chat` is the summary's chat, null once it is deleted. Esc and «×» close it, unless a
 * modal dialog stands over it; focus goes back where it was. A file that cannot be read is told by `onFailed`, and the
 * panel waits for `verdict`, the feed read again, to tell a deleted file from another refusal.
 */
export function SummaryDrawer({
  root,
  path,
  when,
  chat,
  onClose,
  onOpenChat,
  onShowFile,
  onFailed,
  verdict,
}: {
  root: string;
  path: string;
  when: string;
  chat: string | null;
  onClose: () => void;
  onOpenChat: (chat: string) => void;
  onShowFile: () => void;
  onFailed: () => void;
  verdict?: SummaryVerdict;
}) {
  const [shown, setShown] = useState<Shown>({ state: "loading" });
  const closeButton = useRef<HTMLButtonElement>(null);
  const onCloseRef = useRef(onClose);
  onCloseRef.current = onClose;
  const onFailedRef = useRef(onFailed);
  onFailedRef.current = onFailed;

  useEffect(() => {
    const returnTo = document.activeElement as HTMLElement | null;
    closeButton.current?.focus();
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape" && !document.querySelector('[aria-modal="true"]')) onCloseRef.current();
    };
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("keydown", onKey);
      returnTo?.focus?.();
    };
  }, []);

  useEffect(() => {
    let cancelled = false;
    setShown({ state: "loading" });
    openCreated(root, "summary", path)
      .then((view) => {
        if (!cancelled) setShown({ state: "shown", text: view.before + (view.marked ?? "") + view.after });
      })
      .catch((failure) => {
        if (cancelled) return;
        setShown({ state: "failed", message: errorMessage(failure) });
        onFailedRef.current();
      });
    return () => {
      cancelled = true;
    };
  }, [root, path]);

  return (
    <div role="dialog" aria-label={TITLE} className="summary-drawer">
      <header className="summary-drawer-head">
        <span className="feed-icon feed-icon--summary">
          <ActionIcon kind="sum" />
        </span>
        <div className="summary-drawer-titles">
          <p className="summary-drawer-title">
            {TITLE} · {when}
          </p>
          <p className="summary-drawer-path" title={path}>
            {path}
          </p>
        </div>
        <button ref={closeButton} type="button" className="icon-button summary-drawer-close" aria-label="Закрыть" title="Закрыть" onClick={onClose}>
          ×
        </button>
      </header>
      <div className="summary-drawer-body">
        {(shown.state === "loading" || (shown.state === "failed" && verdict === undefined)) && (
          <p className="modal-note">Открываю…</p>
        )}
        {shown.state === "failed" && verdict !== undefined && (
          <p role="alert" className="error">
            {verdict === "missing" ? MISSING : shown.message}
          </p>
        )}
        {shown.state === "shown" && <MarkdownText text={shown.text} />}
      </div>
      <footer className="summary-drawer-foot">
        {chat === null ? (
          <p className="chat-hint">Чат сводки удалён</p>
        ) : (
          <button type="button" className="button-primary" onClick={() => onOpenChat(chat)}>
            Открыть чат
          </button>
        )}
        <button type="button" className="button-quiet" onClick={onShowFile}>
          Показать в дереве
        </button>
      </footer>
    </div>
  );
}
