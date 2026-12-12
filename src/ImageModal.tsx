import { convertFileSrc } from "@tauri-apps/api/core";
import { useEffect, useRef, useState } from "react";

import type { FailureVerdict } from "./VideoPlayer";

/** An infographic of the project as the viewer lists it: its file and the moment shown for it. */
export type Version = { path: string; when: string };

const TITLE = "Инфографика";

const FAILURE_TEXT: Record<FailureVerdict, { title: string; detail: string }> = {
  missing: { title: "Файл не найден", detail: "Его удалили мимо приложения. Карточка убрана из ленты." },
  unplayable: { title: "Не удалось показать картинку", detail: "Файл на месте, но окно не может его показать." },
};

/**
 * One version large: a click switches between fitting the window and its natural size. Keyed by its path, so another
 * version starts afresh and a version paged back to is loaded, and may fail, once more.
 */
function ImageStage({ path, onFailed, verdict }: { path: string; onFailed?: () => void; verdict?: FailureVerdict }) {
  const [natural, setNatural] = useState(false);
  const [failed, setFailed] = useState(false);

  /** A missing file and an unreadable one look alike to `<img>`, so whether the file is gone is left to the feed. */
  function fail() {
    if (failed) return;
    setFailed(true);
    onFailed?.();
  }

  if (failed) {
    return (
      <div className="image-missing" role="status">
        {verdict === undefined ? (
          <p>Проверяю файл…</p>
        ) : (
          <>
            <p className="image-missing-title">{FAILURE_TEXT[verdict].title}</p>
            <p>{FAILURE_TEXT[verdict].detail}</p>
          </>
        )}
      </div>
    );
  }
  return (
    <div className={natural ? "image-stage image-stage--natural" : "image-stage"}>
      <img src={convertFileSrc(path)} alt={TITLE} onClick={() => setNatural((was) => !was)} onError={fail} />
    </div>
  );
}

/**
 * The project's infographics over the window, opened on `current`: its header tells which version it is, the strip on
 * the left lists them all newest on top. `versions` go oldest first, so the first is «версия 1». A click on the image
 * switches between fitting the window and its natural size; Esc, «Закрыть» or a click beside it closes it, and focus
 * goes back where it was.
 */
export function ImageModal({
  versions,
  current,
  onSelect,
  onClose,
  onFailed,
  verdict,
}: {
  versions: Version[];
  current: Version;
  onSelect: (version: Version) => void;
  onClose: () => void;
  /** Heard once the shown image cannot be read, so the feed reads itself again and tells whether the file is still there. */
  onFailed?: () => void;
  /** What the feed found after `onFailed`; until told, the viewer says it is checking. */
  verdict?: FailureVerdict;
}) {
  const closeButton = useRef<HTMLButtonElement>(null);
  const index = versions.findIndex((version) => version.path === current.path);
  const others = versions.some((version) => version.path !== current.path);

  /** One version on, round; from a version no longer listed, any step goes to the newest. */
  function step(by: number) {
    if (!others) return;
    const to = index < 0 ? versions.length - 1 : (index + by + versions.length) % versions.length;
    onSelect(versions[to]);
  }

  const keys = useRef<(event: KeyboardEvent) => void>(() => {});
  keys.current = (event) => {
    if (event.key === "Escape") onClose();
    else if (event.key === "ArrowRight") step(1);
    else if (event.key === "ArrowLeft") step(-1);
    else return;
    event.preventDefault();
  };

  useEffect(() => {
    const returnTo = document.activeElement as HTMLElement | null;
    closeButton.current?.focus();
    const onKey = (event: KeyboardEvent) => keys.current(event);
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("keydown", onKey);
      returnTo?.focus?.();
    };
  }, []);

  return (
    <div className="modal-backdrop image-backdrop" onMouseDown={(event) => event.target === event.currentTarget && onClose()}>
      <div role="dialog" aria-modal="true" aria-label={TITLE} className="modal image-viewer">
        <header className="image-head">
          <p className="image-title">
            {TITLE} · {current.when}
            {index >= 0 && ` · версия ${index + 1} из ${versions.length}`}
          </p>
          <div className="image-paging">
            <button type="button" className="image-step" aria-label="Предыдущая версия" disabled={!others} onClick={() => step(-1)}>
              ‹
            </button>
            <button type="button" className="image-step" aria-label="Следующая версия" disabled={!others} onClick={() => step(1)}>
              ›
            </button>
          </div>
          <button ref={closeButton} type="button" className="modal-close" onClick={onClose}>
            Закрыть
          </button>
        </header>
        <div className="image-body">
          <div className="image-strip">
            <ul className="image-versions" aria-label="Версии">
              {versions
                .map((version, number) => ({ version, number: number + 1 }))
                .reverse()
                .map(({ version, number }) => (
                  <li key={version.path}>
                    <button
                      type="button"
                      className="image-version"
                      aria-label={`Версия ${number} · ${version.when}`}
                      aria-current={version.path === current.path ? "true" : undefined}
                      onClick={() => onSelect(version)}
                    >
                      <img src={convertFileSrc(version.path)} alt="" />
                      <span className="image-version-when">{version.when}</span>
                    </button>
                  </li>
                ))}
            </ul>
            {!others && <p className="image-alone">Других версий пока нет</p>}
          </div>
          <ImageStage key={current.path} path={current.path} onFailed={onFailed} verdict={verdict} />
        </div>
      </div>
    </div>
  );
}
