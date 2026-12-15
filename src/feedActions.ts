import type { ActionKind } from "./ActionTile";
import type { CreationStage, DiscussionStep } from "./api";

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
 * What is being created now: its kind, its stage, and when it began — null for a creation found running after the
 * window was reloaded; `stop` asks the app to stop it.
 */
export type Creating = { kind: ActionKind; stage: CreationStage; startedAt: number | null; stop?: () => void };

/**
 * A panel's actions in the row's order, what it is creating now, and what it tells of a creation the person stopped,
 * for the feed to show.
 */
export type ActionSet = { actions: FeedAction[]; creating: Creating | null; notice?: string | null };

/** How long the feed tells that a creation was stopped. */
export const NOTICE_MS = 5000;

export const NO_ACTIONS: ActionSet = { actions: [], creating: null };

export const STAGES: readonly CreationStage[] = ["sending", "generating", "saving"];

export const STAGE_NAMES: Record<CreationStage, string> = {
  sending: "отправка",
  generating: "генерация",
  saving: "сохранение",
};

export const CREATING_NAMES: Record<ActionKind, string> = {
  sum: "Сводка",
  report: "Сверка",
  doc: "Документ",
  info: "Инфографика",
  pod: "Подкаст",
  vid: "Видео",
};

/** How long a kind of media usually takes, as the notebook makes it. */
export const USUALLY: Partial<Record<ActionKind, string>> = {
  info: "обычно 2–3 минуты",
  pod: "обычно 10–30 минут",
  vid: "обычно 5–15 минут",
};

/**
 * The stage of a summary or a draft at its step: the materials go first, the notebook's answers are the generation,
 * saving the summary's file is the last. No step told (not yet, or no more once the run ended) leaves `current` as
 * it is, so a stage never goes back.
 */
export function discussionStage(step: DiscussionStep | null, current: CreationStage): CreationStage {
  if (step === null) return current;
  if (step === "materials") return "sending";
  if (step === "saving") return "saving";
  return "generating";
}
