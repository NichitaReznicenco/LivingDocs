import { mockIPC } from "@tauri-apps/api/mocks";

import type {
  Accounts,
  ConsentState,
  DocumentView,
  EditProposal,
  KnowledgeStatus,
  PackageFiles,
  Remark,
  Settings,
  SyncSummary,
} from "../api";

/**
 * Dev-only: an in-memory backend for `vite dev` in a browser, so the window can be opened and checked without Tauri.
 * URL parameters pick a scenario: `provider=notebooklm`, `consent=unasked|refused|given` (the notebook's),
 * `claude=unasked|refused|given`, `sync=fail`. Imported by `main.tsx` only under `import.meta.env.DEV`.
 */

const ROOT = "D:\\demo\\LivingDocs";
const OTHER_ROOT = "D:\\demo\\Other";
const SYNC_MS = 2000;
const SETTINGS_KEY = "livingdocs.dev.settings";

const SUMMARY: SyncSummary = {
  project: "LivingDocs",
  packages: [
    { name: "Обзор проекта", kind: "docs", status: "unchanged", source_id: "s1" },
    { name: "Глоссарий домена", kind: "docs", status: "replaced", source_id: "s2" },
    { name: "Архитектурные решения", kind: "docs", status: "unchanged", source_id: "s3" },
    {
      name: "Документация заказчика",
      kind: "client",
      status: "unchanged",
      source_id: "s4",
      warnings: ["docs/client/originals/scan.pdf — нет текстового слоя, файл пропущен"],
    },
    { name: "Код: crates", kind: "code", status: "added", source_id: "s5" },
    { name: "Код: src", kind: "code", status: "unchanged", source_id: "s6" },
  ],
};

const FILES: PackageFiles[] = [
  { name: "Обзор проекта", kind: "docs", state: "in_notebook", files: ["README.md", "docs/architecture.md"] },
  { name: "Глоссарий домена", kind: "docs", state: "in_notebook", files: ["CONTEXT.md"] },
  {
    name: "Архитектурные решения",
    kind: "docs",
    state: "in_notebook",
    files: ["docs/adr/0001-rust-core.md", "docs/adr/0002-app-side-manifest.md"],
  },
  {
    name: "Документация заказчика",
    kind: "client",
    state: "in_notebook",
    files: ["docs/client/project.md", "docs/client/features/F-004-new-interface.md"],
    left_out: ["docs/client/originals/scan.pdf"],
  },
  {
    name: "Код: crates",
    kind: "code",
    state: "in_notebook",
    files: ["crates/livingdocs-core/src/sync.rs", "crates/livingdocs-core/src/composer.rs"],
  },
  { name: "Код: src", kind: "code", state: "in_notebook", files: ["src/Shell.tsx", "src/ChatPanel.tsx"] },
];

function consentFrom(value: string | null, fallback: ConsentState): ConsentState {
  if (value === "unasked") return { allowed: false, answered: false, problem: null };
  if (value === "refused") return { allowed: false, answered: true, problem: null };
  if (value === "given") return { allowed: true, answered: true, problem: null };
  return fallback;
}

function loadSettings(params: URLSearchParams): Settings {
  let stored: Partial<Settings> = {};
  try {
    stored = JSON.parse(localStorage.getItem(SETTINGS_KEY) ?? "{}") as Partial<Settings>;
  } catch {
    stored = {};
  }
  const provider = params.get("provider") === "notebooklm" ? "notebooklm" : (stored.provider ?? "fake");
  return { provider, notebooklm_path: stored.notebooklm_path ?? null, theme: stored.theme ?? "system" };
}

function now(): string {
  return new Date().toISOString();
}

const pause = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

export function installBrowserBackend(params: URLSearchParams) {
  let settings = loadSettings(params);
  const failing = params.get("sync") === "fail";
  const consents = new Map<string, ConsentState>();
  const editConsents = new Map<string, ConsentState>();
  const syncs = new Map<string, { startedAt: number; finishedAt: string | null }>();
  let remarks: Remark[] = [];

  const notebookConsent = (root: string) =>
    consents.get(root) ?? consentFrom(params.get("consent"), { allowed: true, answered: true, problem: null });
  const editModelConsent = (root: string) =>
    editConsents.get(root) ?? consentFrom(params.get("claude"), { allowed: false, answered: false, problem: null });

  function status(root: string): KnowledgeStatus {
    if (settings.provider === "notebooklm" && !notebookConsent(root).allowed) {
      return { state: "not_sent", summary: null, error: null, finished_at: null };
    }
    const sync = syncs.get(root);
    if (!sync) return { state: "idle", summary: null, error: null, finished_at: null };
    if (Date.now() - sync.startedAt < SYNC_MS) {
      return { state: "syncing", summary: sync.finishedAt ? SUMMARY : null, error: null, finished_at: sync.finishedAt };
    }
    sync.finishedAt ??= now();
    if (failing) {
      return {
        state: "failed",
        summary: SUMMARY,
        error: {
          kind: "provider",
          message:
            "Блокнот принадлежит другому аккаунту Google: войдите в нужный аккаунт командой «notebooklm login» и повторите",
        },
        finished_at: sync.finishedAt,
      };
    }
    return { state: "fresh", summary: SUMMARY, error: null, finished_at: sync.finishedAt };
  }

  function accounts(): Accounts {
    return {
      notebook: settings.provider === "fake" ? { state: "not_supported" } : { state: "known", email: "demo@example.com" },
      claude_code: { state: "found", version: "2.1.3" },
    };
  }

  function openFile(path: string): DocumentView {
    return {
      path,
      kind: "docs",
      page: null,
      before: `# ${path}\n\nДемонстрационный файл браузерного режима.\n`,
      marked: null,
      after: "",
    };
  }

  const answered = (allowed: unknown): ConsentState => ({ allowed: allowed as boolean, answered: true, problem: null });

  const commands: Record<string, (args: Record<string, unknown>) => unknown> = {
    default_project_root: () => ROOT,
    get_settings: () => settings,
    save_settings: ({ settings: next }) => {
      settings = next as Settings;
      localStorage.setItem(SETTINGS_KEY, JSON.stringify(settings));
      return null;
    },
    get_consent: ({ root }) => notebookConsent(root as string),
    set_consent: ({ root, allowed }) => {
      consents.set(root as string, answered(allowed));
      return answered(allowed);
    },
    get_edit_model_consent: ({ root }) => editModelConsent(root as string),
    set_edit_model_consent: ({ root, allowed }) => {
      editConsents.set(root as string, answered(allowed));
      return answered(allowed);
    },
    open_project: ({ root }) => {
      const previous = syncs.get(root as string);
      syncs.set(root as string, { startedAt: Date.now(), finishedAt: previous?.finishedAt ?? null });
      return status(root as string);
    },
    knowledge_status: ({ root }) => status(root as string),
    accounts,
    project_files: () => FILES,
    open_file: ({ path }) => openFile(path as string),
    open_citation: ({ package: pkg }) => openFile(String(pkg)),
    discussion: () => ({ remarks }),
    ask_in_discussion: async ({ question }) => {
      await pause(800);
      const text = `Демонстрационный ответ на «${String(question)}»: блокнот отвечает по документам и коду проекта.`;
      remarks = [
        ...remarks,
        { kind: "question", text: String(question), citations: [], at: now() },
        { kind: "answer", text, citations: [], at: now() },
      ];
      return { answer: text, citations: [], ...(failing ? { knowledge_may_be_stale: true } : {}) };
    },
    new_discussion: () => {
      remarks = [];
      return null;
    },
    latest_report: () => null,
    analysis_state: () => ({ state: "idle" }),
    draftable_documents: () => ["README.md", "docs/architecture.md"],
    discussion_step: () => null,
    propose_edits: async (): Promise<EditProposal> => {
      await pause(1200);
      return { edits: [], file_hashes: {}, warnings: [] };
    },
    cancel_edits: () => null,
    media_supported: () => true,
    media_state: () => ({ infographic: null, podcast: null, video: null, generating: null }),
    "plugin:dialog|open": () => OTHER_ROOT,
  };

  mockIPC((cmd, args) => {
    const handler = commands[cmd];
    if (!handler) throw { kind: "internal", message: `Браузерный режим: команда «${cmd}» не поддержана` };
    return handler((args ?? {}) as Record<string, unknown>);
  });
}
