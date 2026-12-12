import { useEffect, useId, useRef, useState } from "react";

import { errorMessage, openFile, projectFeed } from "./api";
import { MarkdownText, headingsOf } from "./MarkdownText";

type Shown = { state: "loading" } | { state: "shown"; text: string } | { state: "failed"; message: string };

const INLINE_MARKS = /\*\*|`/g;
const MISSING = "Файл не найден";

/** Whether the feed, read anew, no longer lists the document: then its file is gone, not merely refused. */
async function goneFromFeed(root: string, path: string): Promise<boolean> {
  try {
    const items = await projectFeed(root);
    return !items.some((item) => item.kind === "document" && item.path === path);
  } catch {
    return false;
  }
}

/**
 * A project document in a tab of the middle column: the outline of its Markdown headings on the left, the laid-out
 * text on the right. It reads the file when the tab opens and again each time `read` grows; a text already shown stays
 * until the new one comes, so the place in it holds. A file it cannot read is told by `onFailed`, so the window reads
 * the feed again, and named «Файл не найден» once the feed no longer lists it.
 */
export function DocumentTab({
  root,
  path,
  read = 0,
  onFailed,
}: {
  root: string;
  path: string;
  read?: number;
  onFailed?: () => void;
}) {
  const [shown, setShown] = useState<Shown>({ state: "loading" });
  const anchors = useId();
  const onFailedRef = useRef(onFailed);
  onFailedRef.current = onFailed;

  useEffect(() => {
    let cancelled = false;
    setShown((before) => (before.state === "shown" ? before : { state: "loading" }));
    openFile(root, path)
      .then((view) => {
        if (!cancelled) setShown({ state: "shown", text: view.before + (view.marked ?? "") + view.after });
      })
      .catch(async (failure) => {
        if (cancelled) return;
        onFailedRef.current?.();
        const gone = await goneFromFeed(root, path);
        if (!cancelled) setShown({ state: "failed", message: gone ? MISSING : errorMessage(failure) });
      });
    return () => {
      cancelled = true;
    };
  }, [root, path, read]);

  if (shown.state === "loading") return <p className="modal-note">Открываю…</p>;
  if (shown.state === "failed") {
    return (
      <p role="alert" className="error">
        {shown.message}
      </p>
    );
  }

  const headings = headingsOf(shown.text);
  const headingId = (index: number) => `${anchors}-${index}`;
  return (
    <div className="doc-view">
      {headings.length > 0 && (
        <nav aria-label="Оглавление" className="doc-outline">
          {headings.map((heading, index) => (
            <button
              key={index}
              type="button"
              className={`doc-outline-item doc-outline-item--${heading.level}`}
              onClick={() => document.getElementById(headingId(index))?.scrollIntoView({ block: "start", behavior: "smooth" })}
            >
              {heading.text.replace(INLINE_MARKS, "")}
            </button>
          ))}
        </nav>
      )}
      <article className="doc-text">
        <MarkdownText text={shown.text} headingId={headingId} />
      </article>
    </div>
  );
}
