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

type Answer = { state: "listed"; packages: PackageFiles[] } | { state: "failed"; message: string };

/** An answer with the folder and provider it was asked for; shown only while both are still current. */
type Listing = { root: string; provider: Settings["provider"] | null; answer: Answer };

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
  const [listing, setListing] = useState<Listing | null>(null);

  useEffect(() => {
    if (requestedRoot === "") return;
    let cancelled = false;
    const keep = (answer: Answer) => {
      if (!cancelled) setListing({ root: requestedRoot, provider, answer });
    };
    const timer = setTimeout(() => {
      projectFiles(requestedRoot)
        .then((packages) => keep({ state: "listed", packages }))
        .catch((failure) => keep({ state: "failed", message: errorMessage(failure) }));
    }, TYPING_PAUSE_MS);
    return () => {
      cancelled = true;
      clearTimeout(timer);
    };
  }, [requestedRoot, provider, refresh]);

  const answer =
    listing !== null && listing.root === requestedRoot && listing.provider === provider ? listing.answer : null;

  return (
    <section aria-label="Файлы проекта" className="files">
      <h2>Файлы проекта</h2>
      {requestedRoot === "" && <p className="files-note">Укажите папку проекта</p>}
      {answer?.state === "failed" && <p className="files-note">{answer.message}</p>}
      {answer?.state === "listed" && (
        <ul className="file-packages">
          {answer.packages.map((item) => (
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
