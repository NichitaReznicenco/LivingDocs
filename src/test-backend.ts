import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { vi } from "vitest";

import type { Accounts, ChatEntry, ConsentState, KnowledgeStatus, Settings } from "./api";

/** Test-only: the backend the whole window talks to, each command overridable by a test. */
export type Handlers = Record<string, (args: Record<string, unknown>) => unknown>;
export type Call = { cmd: string; args: unknown };

export const PROJECT = "D:\\LivingDocs";
export const FAKE_SETTINGS: Settings = { mode: "test", notebooklm_path: null, theme: "system" };
export const REAL_SETTINGS: Settings = { mode: "normal", notebooklm_path: null, theme: "system" };
export const GIVEN: ConsentState = { allowed: true, answered: true, problem: null };
export const REFUSED: ConsentState = { allowed: false, answered: true, problem: null };
export const UNASKED: ConsentState = { allowed: false, answered: false, problem: null };

export const FRESH: KnowledgeStatus = {
  state: "fresh",
  summary: { project: "LivingDocs", packages: [{ name: "Обзор проекта", kind: "docs", status: "unchanged", source_id: "s1" }] },
  error: null,
  finished_at: "2026-12-09T10:41:00+02:00",
};

export const SIGNED_IN: Accounts = {
  notebook: { state: "known", email: "me@example.com" },
  claude_code: { state: "found", version: "2.1.3" },
};

export const FIRST_CHAT: ChatEntry = {
  id: "1",
  title: "Новый чат",
  created_at: "2026-12-09T09:00:00+02:00",
  last_at: "2026-12-09T09:00:00+02:00",
  archived: false,
};

const consentAnswer =({ allowed }: Record<string, unknown>): ConsentState => ({
  allowed: allowed as boolean,
  answered: true,
  problem: null,
});

export const WINDOW: Handlers = {
  default_project_root: () => PROJECT,
  remember_project: () => null,
  open_test_project: () => PROJECT,
  reset_test_project: () => PROJECT,
  running_operation: () => null,
  get_settings: () => FAKE_SETTINGS,
  save_settings: () => null,
  get_consent: () => GIVEN,
  set_consent: consentAnswer,
  get_edit_model_consent: () => GIVEN,
  set_edit_model_consent: consentAnswer,
  open_project: () => FRESH,
  knowledge_status: () => FRESH,
  project_layers: () => [],
  accounts: () => SIGNED_IN,
  check_login: () => ({ state: "signed_in", email: "me@example.com" }),
  project_files: () => [],
  chats: () => [FIRST_CHAT],
  create_chat: () => FIRST_CHAT,
  rename_chat: () => null,
  archive_chat: () => null,
  delete_chat: () => null,
  start_chats_over: () => "D:\\LivingDocs\\chats.damaged.json",
  changed_files: () => [],
  discussion: () => ({ remarks: [] }),
  analysis_state: () => ({ state: "idle" }),
  draftable_documents: () => [],
  discussion_step: () => null,
  creations_running: () => [],
  finished_draft: () => null,
  draft_failure: () => null,
  chat_question: () => null,
  summary_failure: () => null,
  forget_draft: () => null,
  media_supported: () => true,
  hide_to_tray: () => null,
  tray_podcast_state: () => null,
  project_feed: () => [],
  media_state: () => ({ infographic: null, podcast: null, video: null, generating: null }),
  media_generating: () => null,
  media_failure: () => null,
  ask_in_discussion: () => ({ answer: "Ответ блокнота", citations: [] }),
};

/** Mocks every command of the window; an unknown one throws, so a test sees a command it did not expect. */
export function mockWindow(handlers: Handlers = {}): Call[] {
  const calls: Call[] = [];
  mockWindows("main");
  mockIPC(
    (cmd, args) => {
      calls.push({ cmd, args });
      const handler = { ...WINDOW, ...handlers }[cmd];
      if (!handler) throw new Error(`unexpected command ${cmd}`);
      return handler((args ?? {}) as Record<string, unknown>);
    },
    { shouldMockEvents: true },
  );
  return calls;
}

export const callsOf = (calls: Call[], cmd: string) => calls.filter((call) => call.cmd === cmd).map((call) => call.args);

/** A `matchMedia` whose `prefers-color-scheme: dark` answer the test sets and changes. */
export function mockColorScheme(dark: boolean) {
  const listeners = new Set<(event: { matches: boolean }) => void>();
  const query = {
    get matches() {
      return dark;
    },
    media: "(prefers-color-scheme: dark)",
    addEventListener: (_: string, listener: (event: { matches: boolean }) => void) => listeners.add(listener),
    removeEventListener: (_: string, listener: (event: { matches: boolean }) => void) => listeners.delete(listener),
  };
  window.matchMedia = (() => query) as unknown as typeof window.matchMedia;
  return {
    set(next: boolean) {
      dark = next;
      listeners.forEach((listener) => listener({ matches: next }));
    },
  };
}

/** jsdom has no media playback: play and pause only tell their events, as a real element does once it obeys. */
export function stubPlayback() {
  const play = vi.spyOn(HTMLMediaElement.prototype, "play").mockImplementation(function (this: HTMLMediaElement) {
    this.dispatchEvent(new Event("play"));
    return Promise.resolve();
  });
  const pause = vi.spyOn(HTMLMediaElement.prototype, "pause").mockImplementation(function (this: HTMLMediaElement) {
    this.dispatchEvent(new Event("pause"));
  });
  return { play, pause };
}
