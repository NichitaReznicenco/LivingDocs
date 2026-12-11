import type { ActionKind } from "./ActionTile";
import { formatElapsed } from "./elapsed";

/**
 * One action of the feed's row as the window knows it: its kind, its caption under the badge and its full name,
 * why it may be held (`hints`, also the cost of the analysis), whether it is held now, and how it starts.
 */
export type FeedAction = {
  kind: ActionKind;
  caption: string;
  label: string;
  hints: string[];
  disabled: boolean;
  run: () => void;
};

/**
 * What is being created now: its kind, its step when the app tells one, and when it began — null for a creation
 * found running after the window was reloaded.
 */
export type Creating = { kind: ActionKind; step: string | null; startedAt: number | null };

/** A panel's actions in the row's order, and what it is creating now. */
export type ActionSet = { actions: FeedAction[]; creating: Creating | null };

export const NO_ACTIONS: ActionSet = { actions: [], creating: null };

const CHAT_NAMES: Partial<Record<ActionKind, string>> = { sum: "Сводка", report: "Сверка", doc: "Документ" };

const MEDIA_LINES: Partial<Record<ActionKind, { running: string; usually: string }>> = {
  info: { running: "Инфографика генерируется", usually: "обычно 2–3 минуты" },
  pod: { running: "Подкаст генерируется", usually: "обычно 10–30 минут" },
  vid: { running: "Видео генерируется", usually: "обычно 5–15 минут" },
};

/**
 * The feed's line for a creation: «Сверка: <step>», «Сводка — <step>», «Документ — <step>» for the chat's; for media
 * «<kind> генерируется — <usually> · 0:42», or «<kind> генерируется…» when its start is unknown.
 */
export function creatingLine(creating: Creating, elapsedSeconds: number): string {
  const media = MEDIA_LINES[creating.kind];
  if (media !== undefined) {
    return creating.startedAt === null
      ? `${media.running}…`
      : `${media.running} — ${media.usually} · ${formatElapsed(elapsedSeconds)}`;
  }
  const name = CHAT_NAMES[creating.kind] ?? creating.kind;
  if (creating.step === null) return `${name}…`;
  return creating.kind === "report" ? `${name}: ${creating.step}` : `${name} — ${creating.step}`;
}
