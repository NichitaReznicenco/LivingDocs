import { useEffect, useState } from "react";

import { PackageFiles, Settings, errorMessage, projectFiles } from "./api";

/** Typing a path fires a change per keystroke; each lookup reads every document of the project. */
const TYPING_PAUSE_MS = 250;

function stateText(item: PackageFiles): string {
  switch (item.state) {
    case "in_notebook":
      return "в блокноте";
    case "changed":
      return "изменён — синхронизируйте";
    case "not_in_notebook":
      return "не в блокноте";
    case "skipped":
      return `пропущен: ${item.reason}`;
    case "failed":
      return `ошибка: ${item.reason}`;
  }
}

type Listing = { state: "empty" } | { state: "listed"; packages: PackageFiles[] } | { state: "failed"; message: string };

/**
 * The project's documentation as the notebook gets it: packages and the files each is built from.
 * Asked again whenever the folder, the provider or `refresh` (bumped after every sync) changes.
 */
export function ProjectFiles({
  root,
  provider,
  refresh,
}: {
  root: string;
  provider: Settings["provider"] | null;
  refresh: number;
}) {
  const requestedRoot = root.trim();
  const [listing, setListing] = useState<Listing>({ state: "empty" });

  useEffect(() => {
    if (requestedRoot === "") {
      setListing({ state: "empty" });
      return;
    }
    let cancelled = false;
    const timer = setTimeout(() => {
      projectFiles(requestedRoot)
        .then((packages) => {
          if (!cancelled) setListing({ state: "listed", packages });
        })
        .catch((failure) => {
          if (!cancelled) setListing({ state: "failed", message: errorMessage(failure) });
        });
    }, TYPING_PAUSE_MS);
    return () => {
      cancelled = true;
      clearTimeout(timer);
    };
  }, [requestedRoot, provider, refresh]);

  return (
    <section aria-label="Файлы проекта" className="files">
      <h2>Файлы проекта</h2>
      {requestedRoot === "" && <p className="files-note">Укажите папку проекта</p>}
      {requestedRoot !== "" && listing.state === "failed" && <p className="files-note">{listing.message}</p>}
      {requestedRoot !== "" && listing.state === "listed" && (
        <ul className="file-packages">
          {listing.packages.map((item) => (
            <li key={item.name} aria-label={item.name} className={`file-package file-package--${item.state}`}>
              <div className="file-package-head">
                <span className="file-package-name">{item.name}</span>
                <span className="file-package-state">{stateText(item)}</span>
              </div>
              {item.files.length > 0 && (
                <ul className="file-list">
                  {item.files.map((file) => (
                    <li key={file} title={file}>
                      {file}
                    </li>
                  ))}
                </ul>
              )}
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
