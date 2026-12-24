import { useEffect, useState } from "react";

import { DiffBlock, errorMessage, OriginalVersion, originalVersions, versionChanges } from "./api";
import { DiffView } from "./diffView";
import { whenOf } from "./moments";

/** Whether versions are kept of the file at `path`: it came from the client, whatever layer it is marked with. */
export function isOriginal(path: string): boolean {
  return path.toLowerCase().startsWith("docs/client/originals/");
}

function versionName(version: OriginalVersion): string {
  if (version.kind === "now") return "Сейчас";
  return version.kind === "edit" ? `Правка ${version.number}` : "Как пришло";
}

function whenSaved({ kind, saved_at }: OriginalVersion): string {
  if (kind === "as_came") return "до первой правки";
  return saved_at === null ? "изменено вне приложения" : whenOf(saved_at, new Date());
}

/** «добавлено 2, убрано 1»: how the version differs from the original as it came. */
function differing({ kind, added, removed }: OriginalVersion): string {
  if (kind === "as_came") return "оригинал, не меняется";
  const parts = [added > 0 && `добавлено ${added}`, removed > 0 && `убрано ${removed}`].filter(Boolean);
  return parts.length === 0 ? "как пришло" : parts.join(", ");
}

/**
 * The versions kept of the client's original at `path`, the one on disk first and the one that came last; none for an
 * original never edited. Read anew each time its file on disk is another one, as `sha256` tells; null while it is not
 * known or the file is no original.
 */
export function useVersions(root: string | null, path: string | null, sha256: string | null) {
  const [read, setRead] = useState<{ versions: OriginalVersion[]; failure: string | null }>({ versions: [], failure: null });
  useEffect(() => {
    if (root === null || path === null || sha256 === null) return;
    let live = true;
    originalVersions(root, path)
      .then((versions) => live && setRead({ versions, failure: null }))
      .catch((failure) => live && setRead({ versions: [], failure: errorMessage(failure) }));
    return () => {
      live = false;
    };
  }, [root, path, sha256]);
  return read;
}

/** The versions of an original beside its text, the chosen one lit; any but the present one may be brought back. */
export function VersionsList({
  versions,
  chosen,
  busy,
  onChoose,
  onRestore,
}: {
  versions: OriginalVersion[];
  /** The version compared in the text now; null while the original itself is shown. */
  chosen: OriginalVersion | null;
  busy: boolean;
  onChoose: (version: OriginalVersion) => void;
  onRestore: (version: OriginalVersion) => void;
}) {
  return (
    <aside aria-label="Версии" className="versions">
      <h3>Версии</h3>
      <ol>
        {versions.map((version) => (
          <li key={version.name}>
            <button type="button" aria-current={version === chosen ? "true" : undefined} onClick={() => onChoose(version)}>
              <b>{versionName(version)}</b>
              <span>{whenSaved(version)}</span>
              <small>{differing(version)}</small>
            </button>
          </li>
        ))}
      </ol>
      {chosen !== null && chosen.kind !== "now" && (
        <button type="button" className="button-quiet" disabled={busy} onClick={() => onRestore(chosen)}>
          Вернуть эту версию
        </button>
      )}
    </aside>
  );
}

type Compared = { state: "counting" } | { state: "shown"; blocks: DiffBlock[] } | { state: "failed"; message: string };

/** What a version changes in the original as it came; the version that changes nothing is shown whole. */
export function VersionChanges({ root, path, version, sha256 }: { root: string; path: string; version: OriginalVersion; sha256: string }) {
  const [compared, setCompared] = useState<Compared>({ state: "counting" });
  const { name } = version;

  useEffect(() => {
    let live = true;
    setCompared({ state: "counting" });
    versionChanges(root, path, name)
      .then((blocks) => live && setCompared({ state: "shown", blocks }))
      .catch((failure) => live && setCompared({ state: "failed", message: errorMessage(failure) }));
    return () => {
      live = false;
    };
  }, [root, path, name, sha256]);

  const same = version.added === 0 && version.removed === 0;
  const differs = same ? "не отличается от письма, как оно пришло" : "что отличается от письма, как оно пришло";
  return (
    <>
      <p className="versions-what">{version.kind === "as_came" ? "Так письмо пришло" : `${versionName(version)}: ${differs}`}</p>
      {compared.state === "counting" && <p className="modal-note">Считаю разницу…</p>}
      {compared.state === "failed" && (
        <p role="alert" className="error">
          {compared.message}
        </p>
      )}
      {compared.state === "shown" && <DiffView path={path} blocks={compared.blocks} unfolded={same} />}
    </>
  );
}
