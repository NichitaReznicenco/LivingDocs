import { useEffect, useState } from "react";

import { InfographicImage, Settings, errorMessage, generateInfographic, isCommandError, mediaSupported } from "./api";

type Run = { state: "idle" } | { state: "generating" } | { state: "failed"; message: string; notSynced: boolean };

/** The latest image with the folder it was made for; a failed run later does not take it away. */
type Kept = { root: string; project: string; image: InfographicImage };

const SECOND_MS = 1000;

/** "1:05" */
function formatElapsed(seconds: number): string {
  const minutes = Math.floor(seconds / 60);
  return `${minutes}:${String(seconds % 60).padStart(2, "0")}`;
}

/** Asked again on every provider switch; unknown counts as unsupported, so the button stays hidden. */
function useMediaSupported(provider: Settings["provider"] | null): boolean {
  const [supported, setSupported] = useState(false);

  useEffect(() => {
    setSupported(false);
    if (provider === null) return;
    let cancelled = false;
    mediaSupported()
      .then((answer) => {
        if (!cancelled) setSupported(answer);
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [provider]);

  return supported;
}

/** Seconds since `running` turned true; back to zero when it turns false. */
function useElapsedSeconds(running: boolean): number {
  const [seconds, setSeconds] = useState(0);

  useEffect(() => {
    setSeconds(0);
    if (!running) return;
    const timer = setInterval(() => setSeconds((current) => current + 1), SECOND_MS);
    return () => clearInterval(timer);
  }, [running]);

  return seconds;
}

function folderName(root: string): string {
  return root.split(/[\\/]/).filter(Boolean).pop() ?? root;
}

/**
 * Generates the project's infographic on request only: each run takes minutes and spends quota.
 * `blocked` holds generation while the provider choice is still being saved.
 */
export function InfographicPanel({
  root,
  provider,
  blocked = false,
}: {
  root: string;
  provider: Settings["provider"] | null;
  blocked?: boolean;
}) {
  const supported = useMediaSupported(provider);
  const [run, setRun] = useState<Run>({ state: "idle" });
  const [kept, setKept] = useState<Kept | null>(null);
  const generating = run.state === "generating";
  const elapsed = useElapsedSeconds(generating);

  if (!supported) return null;

  async function generate() {
    if (blocked) return;
    const requested = root.trim();
    setRun({ state: "generating" });
    try {
      const image = await generateInfographic(requested);
      setKept({ root: requested, project: folderName(requested), image });
      setRun({ state: "idle" });
    } catch (failure) {
      setRun({ state: "failed", message: errorMessage(failure), notSynced: isCommandError(failure, "not_synced") });
    }
  }

  const shown = kept !== null && kept.root === root.trim() ? kept : null;

  return (
    <section aria-label="Инфографика" className="infographic">
      <h2>Медиа</h2>
      <div className="row">
        <button type="button" onClick={() => void generate()} disabled={generating || blocked || root.trim() === ""}>
          Инфографика
        </button>
      </div>
      {generating && (
        <p role="status" className="infographic-wait">
          Инфографика генерируется — обычно 2–3 минуты · {formatElapsed(elapsed)}
        </p>
      )}
      {run.state === "failed" &&
        (run.notSynced ? (
          <p role="status" className="chat-hint">
            {run.message}
          </p>
        ) : (
          <p role="alert" className="error">
            {run.message}
          </p>
        ))}
      {shown && (
        <figure className="infographic-result">
          <img src={shown.image.data_url} alt={`Инфографика проекта ${shown.project}`} />
          <figcaption>Сохранено: {shown.image.path}</figcaption>
        </figure>
      )}
    </section>
  );
}
