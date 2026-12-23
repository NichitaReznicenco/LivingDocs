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

/** A creation the person stopped: its kind, what the app told of it, when, and how to start that kind again. */
export type StopNotice = { kind: ActionKind; told: string; at: number; again: () => void };

/** Of two panels' notices, the one stopped last. */
export function latestNotice(a: StopNotice | null | undefined, b: StopNotice | null | undefined): StopNotice | null {
  if (a == null) return b ?? null;
  if (b == null) return a;
  return b.at > a.at ? b : a;
}

/**
 * A panel's actions, everything it is creating now, and the creation the person stopped, for the window to tell over
 * the chat.
 */
export type ActionSet = { actions: FeedAction[]; creating: Creating[]; notice?: StopNotice | null };

const ROW: readonly ActionKind[] = ["sum", "report", "doc", "info", "pod", "vid"];

/** The actions of both panels in the order the row and the rail show them. */
export function inRowOrder(actions: FeedAction[]): FeedAction[] {
  return [...actions].sort((a, b) => ROW.indexOf(a.kind) - ROW.indexOf(b.kind));
}

/** How long the window tells that a creation was stopped. */
export const NOTICE_MS = 8000;

/** What the app says of a creation stopped with nothing left behind; its words in `src-tauri` (`CANCELLED`). */
export const CANCELLED_TEXT = "Создание отменено";

/**
 * «Подкаст: создание отменено, блокнот остановлен», or the app's own words after the kind when it says more — what a
 * stopped media left in the notebook.
 */
export function stopNoticeText({ kind, told }: Pick<StopNotice, "kind" | "told">): string {
  const said = told === CANCELLED_TEXT ? `${CANCELLED_TEXT}, блокнот остановлен` : told;
  return `${CREATING_NAMES[kind]}: ${said.charAt(0).toLowerCase()}${said.slice(1)}`;
}

export const NO_ACTIONS: ActionSet = { actions: [], creating: [] };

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
