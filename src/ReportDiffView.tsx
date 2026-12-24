import { useEffect, useRef, useState } from "react";

import { compareReport, errorMessage, openPlace } from "./api";
import type { Attachment, Decision, Mismatch, PairReport, Place, PlaceNow, ReportComparison, Verdict } from "./api";
import { DocumentModal, Opened } from "./DocumentModal";
import { LAYER_MISSING, LAYER_NAMES } from "./kinds";
import { counted, kindTitle, layersOf, placeLines, QuotedLine, Told } from "./mismatch";
import { verdictLabel, VerdictRows } from "./MismatchDecision";

/** Who is right in the mismatches of one report, by their place in it, picked and not sent to a chat yet. */
export type Picks = Readonly<Record<number, Verdict>>;

/** What a fresh read of the feed says of a report whose files could not be read: still listed, or gone. */
export type ReportVerdict = "listed" | "missing";

type Shown = { state: "loading" } | { state: "shown"; comparison: ReportComparison } | { state: "failed"; message: string };

const TITLE = "Сверка";
const NOTHING_FOUND = "Несоответствий не найдено";
const SHORT_SHA_CHARS = 7;
const UNCOMMITTED_MARK = " + незакоммиченные правки";
const MISMATCH_FORMS: [string, string, string] = ["несоответствие", "несоответствия", "несоответствий"];

function commitLabel({ report }: ReportComparison): string {
  if (report.commit === null) return "вне git";
  return `коммит ${report.commit.slice(0, SHORT_SHA_CHARS)}${report.uncommitted ? UNCOMMITTED_MARK : ""}`;
}

/**
 * The mismatch report of the feed in a window over the app: each mismatch with its layers one under another, then what
 * was not checked. Who is right is picked by a layer's row or told in one's own words; `picks` wait, marked «не
 * отправлено», until «Отправить решение в чат» hands them to `onSend`. A file's name and a quoted line open the file
 * over it at the quote; Esc closes the two one by one. A report that cannot be read is told by `onFailed`, and the
 * window waits for `verdict`, the feed read again, to tell a deleted file from another refusal.
 */
export function ReportDiffView({
  root,
  path,
  when,
  chat,
  picks,
  onPick,
  onSend,
  onClose,
  onDiscuss,
  onFailed,
  verdict,
}: {
  root: string;
  path: string;
  when: string;
  /** The chat open beside, whose decisions are shown; null while none is. */
  chat: string | null;
  picks: Picks;
  onPick: (index: number, verdict: Verdict) => void;
  onSend: (decisions: Decision[]) => Promise<void>;
  onClose: () => void;
  onDiscuss: (attachment: Attachment) => void;
  onFailed: () => void;
  verdict?: ReportVerdict;
}) {
  const [shown, setShown] = useState<Shown>({ state: "loading" });
  const [opened, setOpened] = useState<Opened | null>(null);
  const [sending, setSending] = useState(false);
  const [sendFailure, setSendFailure] = useState<string | null>(null);
  const openings = useRef(0);
  const closeButton = useRef<HTMLButtonElement>(null);
  /** Esc belongs to the file while one is open over the window. */
  const onEscape = useRef(() => {});
  onEscape.current = opened === null ? onClose : () => {};
  const onFailedRef = useRef(onFailed);
  onFailedRef.current = onFailed;

  useEffect(() => {
    const returnTo = document.activeElement as HTMLElement | null;
    closeButton.current?.focus();
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") onEscape.current();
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
    compareReport(root, path, chat)
      .then((comparison) => {
        if (!cancelled) setShown({ state: "shown", comparison });
      })
      .catch((failure) => {
        if (cancelled) return;
        setShown({ state: "failed", message: errorMessage(failure) });
        onFailedRef.current();
      });
    return () => {
      cancelled = true;
    };
  }, [root, path, chat]);

  async function openFile(place: Place) {
    const opening = ++openings.current;
    const current = () => openings.current === opening;
    setOpened({ state: "loading", title: place.path, cited: place.cited_text });
    try {
      const view = await openPlace(root, place);
      if (current()) setOpened({ state: "shown", view, cited: place.cited_text, root });
    } catch (failure) {
      if (current()) setOpened({ state: "failed", title: place.path, message: errorMessage(failure) });
    }
  }

  function closeFile() {
    openings.current += 1;
    setOpened(null);
  }

  const comparison = shown.state === "shown" ? shown.comparison : null;
  const mismatches = comparison?.mismatches ?? [];
  const picked = mismatches.flatMap(({ mismatch }, index): Decision[] => (picks[index] === undefined ? [] : [{ mismatch, verdict: picks[index] }]));
  const settled = mismatches.filter(({ verdict }, index) => (picks[index] ?? verdict) !== null).length;

  async function send() {
    setSending(true);
    setSendFailure(null);
    try {
      await onSend(picked);
    } catch (failure) {
      setSendFailure(errorMessage(failure));
      setSending(false);
    }
  }

  return (
    <>
      <div className="modal-backdrop" onMouseDown={(event) => event.target === event.currentTarget && onClose()}>
        <div role="dialog" aria-modal="true" aria-label={TITLE} className="modal report-window">
          <header className="report-window-head">
            <h2 className="report-window-title">{TITLE}</h2>
            <p className="report-window-when" title={comparison === null ? undefined : commitLabel(comparison)}>
              {mismatches.length === 0 ? when : `${when}, ${counted(mismatches.length, MISMATCH_FORMS)}`}
            </p>
            <button ref={closeButton} type="button" className="icon-button" aria-label="Закрыть" title="Закрыть" onClick={onClose}>
              ×
            </button>
          </header>
          <div className="report-window-body">
            {(shown.state === "loading" || (shown.state === "failed" && verdict === undefined)) && <p className="modal-note">Открываю…</p>}
            {shown.state === "failed" && verdict !== undefined && (
              <p role="alert" className="error">
                {verdict === "missing" ? "Файл не найден" : shown.message}
              </p>
            )}
            {comparison !== null && mismatches.length === 0 && <p className="modal-note">{NOTHING_FOUND}</p>}
            {mismatches.map(({ mismatch, places_now, verdict }, index) => (
              <MismatchView
                key={index}
                mismatch={mismatch}
                now={places_now}
                verdict={picks[index] ?? verdict}
                unsent={picks[index] !== undefined}
                held={sending}
                onDecide={(next) => onPick(index, next)}
                onOpen={(place) => void openFile(place)}
                onDiscuss={() => onDiscuss({ kind: "mismatch", mismatch })}
              />
            ))}
            {comparison !== null && <Notes comparison={comparison} />}
          </div>
          {mismatches.length > 0 && (
            <footer className="report-window-foot">
              <p>
                Решено {settled} из {mismatches.length}.{settled < mismatches.length && " Остальные можно оставить на потом."}
              </p>
              {sendFailure !== null && (
                <p role="alert" className="error">
                  {sendFailure}
                </p>
              )}
              <button type="button" className="button-primary" disabled={picked.length === 0 || chat === null || sending} onClick={() => void send()}>
                Отправить решение в чат
              </button>
            </footer>
          )}
        </div>
      </div>
      {opened && <DocumentModal opened={opened} onClose={closeFile} />}
    </>
  );
}

type PlaceSeen = Place & { now: PlaceNow };

function MismatchView({
  mismatch,
  now,
  verdict,
  unsent,
  held,
  onDecide,
  onOpen,
  onDiscuss,
}: {
  mismatch: Mismatch;
  now: PlaceNow[];
  verdict: Verdict | null;
  unsent: boolean;
  held: boolean;
  onDecide: (verdict: Verdict) => void;
  onOpen: (place: Place) => void;
  onDiscuss: () => void;
}) {
  const places = mismatch.places.map((place, at): PlaceSeen => ({ ...place, now: now[at] ?? { state: "gone" } }));
  /** Asked for as the report has it, without where it stands now. */
  const open = ({ now: _, ...place }: PlaceSeen) => onOpen(place);
  return (
    <article aria-label={mismatch.text} className="report-mismatch">
      <header className="report-mismatch-head">
        <div>
          <h3>
            <Told text={mismatch.text} />
          </h3>
          <p className="report-mismatch-kind">
            <span>{kindTitle(mismatch.kind)}. Кто прав?</span>
            {verdict !== null && (
              <span className={unsent ? "report-mismatch-word report-mismatch-word--unsent" : "report-mismatch-word"}>
                {unsent ? "Не отправлено" : "Решено"}: {verdictLabel(verdict)}
              </span>
            )}
          </p>
        </div>
        <button type="button" className="button-quiet" onClick={onDiscuss}>
          Обсудить
        </button>
      </header>
      <VerdictRows
        groups={layersOf(mismatch, places)}
        onOpenFile={open}
        verdict={verdict}
        held={held}
        onDecide={onDecide}
        render={(own) => own.map((place, index) => <PlaceView key={index} place={place} onOpen={() => open(place)} />)}
      />
    </article>
  );
}

/** What the window says of a place whose quote is no longer where the report saw it. */
const ABSENT_NOTES: Record<Exclude<PlaceNow["state"], "found">, string> = {
  changed: "Место изменилось после сверки",
  not_sent: "Файл в проекте, но сейчас не отправляется в блокнот",
  gone: "Файла больше нет в проекте",
};

/** A quoted line numbered as its file reads now, or as the report saved it with why it is not there any more. */
function PlaceView({ place, onOpen }: { place: PlaceSeen; onOpen: () => void }) {
  const { now } = place;
  const lines = placeLines(now.state === "found" ? { ...place, line_from: now.line_from, line_to: now.line_to } : place);
  return (
    <>
      <QuotedLine
        label={lines}
        layer={place.layer}
        quote={place.cited_text.trim()}
        open={{ name: `${place.path}${place.page === undefined ? ":" : ", "}${lines} — открыть`, run: onOpen }}
      />
      {now.state !== "found" && <p className="problem-absent">{ABSENT_NOTES[now.state]}</p>}
    </>
  );
}

/** "техническая документация ↔ код: не проверена — нет кода" for a pair the analysis did not check. */
function uncheckedNote(pair: PairReport): string | null {
  const layers = `${LAYER_NAMES[pair.left]} ↔ ${LAYER_NAMES[pair.right]}`;
  if (pair.state === "not_checked") return `${layers}: не проверена — ${LAYER_MISSING[pair.missing]}`;
  if (pair.state === "package_failed") return `${layers}: не проверена — пакет «${pair.package}» не собран: ${pair.reason}`;
  return null;
}

/** Under the mismatches: the pairs not checked and the files the analysis went without. */
function Notes({ comparison: { report } }: { comparison: ReportComparison }) {
  const notes = [
    ...report.pairs.map(uncheckedNote).filter((note): note is string => note !== null),
    ...(report.warnings ?? []).map((warning) => `«${warning.package}»: ${warning.text}`),
  ];
  if (notes.length === 0) return null;
  return (
    <div className="report-notes">
      {notes.map((note) => (
        <p key={note}>{note}</p>
      ))}
    </div>
  );
}
