import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";

export type PackageStatus =
  | { status: "added"; source_id: string }
  | { status: "replaced"; source_id: string }
  | { status: "unchanged"; source_id: string }
  | { status: "removed"; reason: string }
  | { status: "skipped"; reason: string }
  | { status: "failed"; reason: string };

export type Freshness = { state: "untracked" | "never_synced" | "up_to_date" | "stale" };

/** Whose word a package is: the project's own documentation, the client's documents, or code. */
export type PackageKind = "docs" | "client" | "code";

/** `warnings` name the files the package left out, such as a PDF without text; absent when there are none. */
export type PackageSummary = { name: string; kind: PackageKind; warnings?: string[] } & PackageStatus;

/**
 * A package as the notebook would get it: the files it is built from and how it compares with the notebook.
 * `left_out` names the files a built package went without, such as a PDF without text; absent when there are none.
 */
export type PackageFiles = { name: string; kind: PackageKind; files: string[]; left_out?: string[] } & (
  | { state: "in_notebook" | "changed" | "not_in_notebook" }
  | { state: "skipped" | "failed"; reason: string }
);

export type SyncSummary = {
  project: string;
  packages: PackageSummary[];
};

/** `system` follows the OS; the quick switch beside the profile picks light or dark. */
export type Theme = "system" | "light" | "dark";

/** Normal: own projects, Gemini Notebook and Claude Code. Test: the built-in test project, nothing leaves the machine. */
export type Mode = "normal" | "test";

/** The notebook provider a mode works through; its data folders are kept apart per provider. */
export type Provider = "fake" | "notebooklm";

export type Settings = {
  mode: Mode;
  notebooklm_path: string | null;
  theme: Theme;
};

export function providerOf(mode: Mode): Provider {
  return mode === "normal" ? "notebooklm" : "fake";
}

/** The PDF and its 1-based page a citation quotes. */
export type CitedPage = { path: string; page: number };

/**
 * The mismatch report's Markdown file a summary's citation of the discussion materials quotes, with the lines of the
 * quote, 1-based and inclusive; `lines` is null when the file does not hold it.
 */
export type CitedReport = { path: string; lines: { from: number; to: number } | null };

/**
 * `package`, `kind`, `commit` and `built_at` are null for a source the manifest does not know;
 * `page` is set only when the quote is found on a page of a client PDF; `report` only for a summary's citation of
 * the discussion materials, absent otherwise.
 */
export type Citation = {
  number: number;
  package: string | null;
  kind: PackageKind | null;
  commit: string | null;
  built_at: string | null;
  cited_text: string;
  page: CitedPage | null;
  report?: CitedReport;
};

/**
 * One file an answer stands on, numbered 1…n in order of first appearance: the number of its footnotes in the answer's
 * text and citations, of its line under the text and of its badge in the tree. `path` is null for footnotes that lead to no file;
 * `lines` are 1-based and inclusive; `footnotes` are the notebook's own numbers it gathers.
 */
export type AnswerSource = {
  number: number;
  path: string | null;
  package: string | null;
  kind: PackageKind | null;
  lines: { from: number; to: number }[];
  footnotes: number[];
};

/**
 * `sources` group the footnotes by file, empty for a summary and an answer without footnotes; `mismatches` are those of
 * the latest report on the lines the answer stands on, absent when there are none;
 * `knowledge_may_be_stale` is true when the project's last auto-sync failed before the question went out; `not_kept`
 * says why the chat could not be written with the answer, which is then in the window only.
 */
export type ChatAnswer = {
  answer: string;
  citations: Citation[];
  sources?: AnswerSource[];
  mismatches?: Decided[];
  knowledge_may_be_stale?: boolean;
  not_kept?: string;
};

/**
 * A remark of a chat; `citations` are empty for a question, a document and edits, `at` is RFC 3339; `sources` are an
 * answer's files as found when it came, absent when there are none. The text of a document is the path it was written
 * to, that of edits the outcome of writing them as the app worded it; a summary is kept without the prepared question
 * it answers; a task is what the edit model was asked to change from a chip of an empty chat; a decision is who is right
 * in a mismatch, its text the decision in a sentence.
 */
export type Remark = {
  kind: "question" | "answer" | "summary" | "document" | "edits" | "task" | "decision";
  text: string;
  citations: Citation[];
  at: string;
  sources?: AnswerSource[];
  /** The file a summary was saved in, relative to the project; absent when it could not be saved. */
  file?: string;
  /** Present and true when `file` is no longer in the project: found anew on every read. */
  file_deleted?: boolean;
  /** What a question was asked with; absent when nothing was attached. */
  attached?: Attachment[];
  /** The mismatches under an answer, as found when it came, each with the word that stands on it now. */
  mismatches?: Decided[];
  decision?: Decision;
  /** Present and true when a later decision on the same mismatch stands in for this one. */
  replaced?: boolean;
};

/** One chat of the project as the app keeps it, so it outlives the window. */
export type Discussion = { remarks: Remark[] };

/**
 * A chat as the list shows it: `title` is its own name, else its first question cut to about 40 characters, else
 * «Новый чат»; `last_at` is the time of its last remark, or of its creation while empty (RFC 3339).
 */
export type ChatEntry = { id: string; title: string; created_at: string; last_at: string; archived: boolean };

/** The project's chats whose name or any remark holds `text`, archived or active, newest last remark first. */
export function listChats(root: string, text: string, archived: boolean): Promise<ChatEntry[]> {
  return invoke<ChatEntry[]>("chats", { root, text, archived });
}

/** An empty active chat named «Новый чат». */
export function createChat(root: string): Promise<ChatEntry> {
  return invoke<ChatEntry>("create_chat", { root });
}

/** A blank title gives back the name of the chat's first question. */
export function renameChat(root: string, chat: string, title: string): Promise<void> {
  return invoke<void>("rename_chat", { root, chat, title });
}

export function archiveChat(root: string, chat: string, archived: boolean): Promise<void> {
  return invoke<void>("archive_chat", { root, chat, archived });
}

/** Forgets the chat; documents written from it stay in the project. */
export function deleteChat(root: string, chat: string): Promise<void> {
  return invoke<void>("delete_chat", { root, chat });
}

/**
 * Sets the project's damaged record of chats aside, kept beside it, and starts an empty one; returns where the damaged
 * one is kept. Refused (`refused`) while the record is sound.
 */
export function startChatsOver(root: string): Promise<string> {
  return invoke<string>("start_chats_over", { root });
}

/** The project's files that differ from git's HEAD (changed, added, deleted), relative to it; none outside git. */
export function changedFiles(root: string): Promise<string[]> {
  return invoke<string[]>("changed_files", { root });
}

/** Whose word an opened file is: a package's kind, or the mismatch report a summary cited. */
export type SourceKind = PackageKind | "report";

/** A project file as the notebook got it, split around the marked fragment; `marked` is null when nothing is marked. */
export type DocumentView = {
  path: string;
  kind: SourceKind;
  /** The PDF page shown alone; null for other files and for a whole PDF shown page by page. */
  page: number | null;
  before: string;
  marked: string | null;
  after: string;
};

/** One of the three parts of a project the analysis compares; the journal is none of them. */
export type Layer = "client" | "tech_docs" | "code";

export type MismatchKind = "contradiction" | "unimplemented" | "unrequested" | "out_of_scope";

/** Exact lines of one side of a mismatch, 1-based and inclusive; `package` and `cited_text` reopen it marked. */
export type Place = {
  layer: Layer;
  package: string;
  path: string;
  line_from: number;
  line_to: number;
  /** The page of a PDF, whose lines are counted within it; absent for other files. */
  page?: number;
  cited_text: string;
  /** Numbers of the item's footnotes that led here, in order of appearance; empty in reports saved before they were kept. */
  footnotes: number[];
};

/** One mismatch as the notebook worded it; `kind` is null when its label is not a known kind. */
export type MismatchItem = { number: number; kind: MismatchKind | null; text: string; places: Place[] };

export type PairReport = { left: Layer; right: Layer } & (
  | { state: "checked"; items: MismatchItem[] }
  | { state: "no_mismatches" }
  | { state: "not_checked"; missing: Layer }
  | { state: "package_failed"; layer: Layer; package: string; reason: string }
);

/** A file a package of the analysis's own sync left out. */
export type SyncWarning = { package: string; text: string };

/**
 * `started_at` is RFC 3339; `commit` is the full HEAD sha, null outside git; `uncommitted` is true when the analysis's
 * own sync sent files that differ from it, absent otherwise and in reports saved before it was kept; `warnings` is
 * absent in reports saved before it was kept and when the sync left nothing out.
 */
export type MismatchReport = {
  started_at: string;
  commit: string | null;
  uncommitted?: boolean;
  pairs: PairReport[];
  warnings?: SyncWarning[];
};

/** A report as saved in the project: `path` is its Markdown file, relative to the project. */
export type SavedReport = { path: string; report: MismatchReport };

/** The stage a creation is at, in the order it goes: the request is sent, the notebook generates, the result is saved. */
export type CreationStage = "sending" | "generating" | "saving";

/**
 * What the app knows of a project's analysis: it runs at a step (worded) and a stage, it failed and why (worded as
 * `analyze` failed, with its step), or neither — a successful one leaves its report file.
 */
export type AnalysisState =
  | { state: "running"; step: string; stage: CreationStage }
  | ({ state: "failed" } & CommandError)
  | { state: "idle" };

/** Syncs the project, asks the notebook one question per pair of layers, saves the report and returns it. */
export function analyzeProject(root: string): Promise<SavedReport> {
  return invoke<SavedReport>("analyze", { root });
}

/** Whether this project's analysis runs or failed; it outlives a window reload, a failure lasts until the next one. */
export function analysisState(root: string): Promise<AnalysisState> {
  return invoke<AnalysisState>("analysis_state", { root });
}

/**
 * Opens the package's file that holds the quote, the one at `path` and on its `page` first: a quote of several files or
 * pages is in each of them.
 */
export function openCitation(root: string, pkg: string, citedText: string, path?: string | null, page?: number): Promise<DocumentView> {
  const at = path ? { path, ...(page === undefined ? {} : { page }) } : {};
  return invoke<DocumentView>("open_citation", { root, package: pkg, citedText, ...at });
}

/** Opens the file a place names with its quote marked, or unmarked when it holds the quote no longer. */
export function openPlace(root: string, place: Place): Promise<DocumentView> {
  return invoke<DocumentView>("open_place", { root, place });
}

/** A file a place stands in, as the notebook gets it; for a PDF, `text` is the text of `page` alone. */
export type ComparedFile = { path: string; page: number | null; text: string };

/**
 * Where a place's quote stands now. `found` names its file in `files`, its lines, 1-based and inclusive, and the
 * quote's span in the file's text (`text.slice(mark_from, mark_to)`); `moved_from` keeps the saved lines when the quote
 * stands elsewhere now. `changed`: the file holds the quote no longer; `not_sent`: the file lies in the project, but no
 * package sends it to the notebook now; `gone`: the file is no longer in the project.
 */
export type PlaceNow =
  | {
      state: "found";
      file: number;
      line_from: number;
      line_to: number;
      mark_from: number;
      mark_to: number;
      moved_from: [number, number] | null;
    }
  | { state: "changed" }
  | { state: "not_sent" }
  | { state: "gone" };

/**
 * One mismatch gathered from the items of a report about the same thing: `text` is the notebook's words without the kind
 * they start with and without footnotes; `silent` are the layers it was looked for in that say nothing of it; `unplaced`,
 * absent when empty, are the layers the notebook quoted whose place was not found, so not silent ones; `shared`,
 * absent when empty, are the numbers of the places another mismatch of the report stands on too, for the backend to tell
 * them apart by: a decision hands it back as it came.
 */
export type Mismatch = { kind: MismatchKind | null; text: string; places: Place[]; silent: Layer[]; unplaced?: Layer[]; shared?: number[] };

/** A person's word on a mismatch: the layer that is right, or how it is to be in words of their own. */
export type Verdict = { by: "layer"; layer: Layer } | { by: "own"; text: string };

export type Decision = { mismatch: Mismatch; verdict: Verdict };

/** A mismatch with the word that stands on it in the open chat, absent while there is none. */
export type Decided = { mismatch: Mismatch; verdict?: Verdict };

/** What a question is asked with: a mismatch, or a step of a summary, `title` null for a summary without steps. */
export type Attachment = { kind: "mismatch"; mismatch: Mismatch } | { kind: "step"; title: string | null; text: string };

/**
 * A saved report with every file its places quote, each once, and `places_now[pair][item][place]` in its order;
 * `mismatches` are its items gathered, each with where its own places stand now and the word on it in the open chat.
 */
export type ReportComparison = {
  path: string;
  report: MismatchReport;
  files: ComparedFile[];
  places_now: PlaceNow[][][];
  mismatches: { mismatch: Mismatch; places_now: PlaceNow[]; verdict: Verdict | null }[];
};

/**
 * The report of the feed at `path` (its Markdown file) with the files its places quote, as they read now, and what is
 * decided in `chat`, the one open.
 */
export function compareReport(root: string, path: string, chat: string | null): Promise<ReportComparison> {
  return invoke<ReportComparison>("compare_report", { root, path, chat });
}

/** Keeps who is right in each mismatch as the chat's next remarks, all of them or none. */
export function keepDecisions(root: string, chat: string, decisions: Decision[]): Promise<void> {
  return invoke<void>("keep_decisions", { root, chat, decisions });
}

/**
 * One side of a mismatch: `line` as its file reads now, within `page` in a PDF, or as the report saved it when the quote
 * is no longer there (`found` is false).
 */
export type ProblemSide = { layer: Layer; path: string; page: number | null; line: number; quote: string; found: boolean };

/** A place in the shown text, `text.slice(from, to)`; `line` is counted within `page` in a PDF. */
export type ProblemSpot = { page: number | null; line: number; from: number; to: number };

/**
 * Something wrong in an opened file. `spots` are all its places there, from top to bottom; none when the text a mismatch
 * quoted is no longer there. `sides` are a mismatch's places, this file's first; `missing` is the symbol a parser
 * expected.
 */
export type FileProblem = {
  source: "analysis" | "syntax" | "link";
  severity: "error" | "warning";
  title: string;
  text: string;
  spots: ProblemSpot[];
  sides: ProblemSide[];
  missing: string | null;
};

/** Why the problems told may not be all of them. */
export type ProblemNote = { kind: "too_large" } | { kind: "script_only" } | { kind: "report_unreadable"; reason: string };

/** `text` is what the spots are counted in: they fit no other text. */
export type FileProblems = { text: string; problems: FileProblem[]; notes: ProblemNote[] };

/** A link of a Markdown file: its address and its span in the file's text. */
export type FileLink = { address: string; from: number; to: number };

/**
 * The problems of a project file, or of the page of a PDF shown alone; with `text`, of the file as it is typed in the
 * window, not saved yet.
 */
export function fileProblems(
  root: string,
  path: string,
  page: number | null,
  text: string | null,
  links: FileLink[],
): Promise<FileProblems> {
  return invoke<FileProblems>("file_problems", { root, path, page, text, links });
}

export function openFile(root: string, path: string): Promise<DocumentView> {
  return invoke<DocumentView>("open_file", { root, path });
}

/**
 * A text file of the project as it lies on disk, for editing: whole (nothing cut out as a secret), with LF line ends and
 * no byte order mark; `sha256` is the hash of the file's bytes, the base a save is checked against.
 */
export type DocumentSource = { path: string; text: string; sha256: string };

/** `changed`: the file is no longer the one read, nothing written, `sha256` is its hash now; `missing`: no file there. */
export type SaveOutcome = { state: "saved"; sha256: string } | { state: "changed"; sha256: string } | { state: "missing" };

/** Reads a file to edit it by hand; one the app does not write to is refused with the reason, as `path: reason`. */
export function documentSource(root: string, path: string): Promise<DocumentSource> {
  return invoke<DocumentSource>("document_source", { root, path });
}

/**
 * The project's own settings of Prettier for a file: the `options` that hold for it and the `file` they are from, or the
 * one `unread` in their place, a program or a kind the app does not read.
 */
export type FormatSettings = { options: Record<string, unknown>; file: string | null; unread: string | null };

export function formatSettings(root: string, path: string): Promise<FormatSettings> {
  return invoke<FormatSettings>("format_settings", { root, path });
}

/** `text` with every line like a secret cut out, as out of a file the app opens: to be shown where it is only read. */
export function readableText(text: string): Promise<string> {
  return invoke<string>("readable_text", { text });
}

/**
 * A version of the client's original: the one on disk now, an edit numbered from the first one on, or the original before
 * any edit. `name` is what it is asked for by. `saved_at` is the moment of its edit (RFC 3339, local), null for the
 * original as it came and for one changed outside the app. `added` and `removed` are the lines it differs by from the
 * original as it came.
 */
export type OriginalVersion = { name: string; saved_at: string | null; added: number; removed: number } & (
  | { kind: "now" | "as_came" }
  | { kind: "edit"; number: number }
);

/** The versions of an original, the present one first; none for one never edited and for a file that is no original. */
export function originalVersions(root: string, path: string): Promise<OriginalVersion[]> {
  return invoke<OriginalVersion[]>("original_versions", { root, path });
}

/** What the version drops from the original as it came and brings to it, its secrets cut out. */
export function versionChanges(root: string, path: string, version: string): Promise<DiffBlock[]> {
  return invoke<DiffBlock[]>("version_changes", { root, path, version });
}

/** Writes the original as the version had it, one more version, while its bytes still hash to `base`. */
export function restoreVersion(root: string, path: string, version: string, base: string): Promise<SaveOutcome> {
  return invoke<SaveOutcome>("restore_version", { root, path, version, base });
}

/** What `text` drops from the document on disk and brings to it, line by line; line ends do not count. */
export function documentChanges(root: string, path: string, text: string): Promise<DiffBlock[]> {
  return invoke<DiffBlock[]>("document_changes", { root, path, text });
}

/** Writes `text` to the file while its bytes still hash to `base`, keeping its line ends. */
export function saveDocument(root: string, path: string, text: string, base: string): Promise<SaveOutcome> {
  return invoke<SaveOutcome>("save_document", { root, path, text, base });
}

/** The kept infographic: its file on disk, the image itself as a `data:` URL, and when it was made (RFC 3339). */
export type InfographicImage = {
  path: string;
  data_url: string;
  made_at: string;
};

export type MediaKind = "infographic" | "podcast" | "video";

/** A kept podcast or video: its file on disk, played through the asset protocol, and when it was made (RFC 3339). */
export type MediaFile = {
  path: string;
  made_at: string;
};

/** A generation running now: its kind and its stage. */
export type MediaGenerating = { kind: MediaKind; stage: CreationStage };

/** The last generation of the project when it failed: what it was making and why, until the next one starts. */
export type MediaFailure = { media: MediaKind; error: CommandError };

/** The project's latest media at the current provider, and what is being generated for it now. */
export type MediaState = {
  infographic: InfographicImage | null;
  podcast: MediaFile | null;
  video: MediaFile | null;
  generating: MediaGenerating | null;
};

/** What the last sync run without a window (the Claude Code `Stop` hook) did to this project. */
export type BackgroundSync = { root: string; finished_at: string } & (
  | { result: "synced"; summary: SyncSummary }
  | { result: "failed"; error: CommandError }
);

export type CommandError = {
  kind:
    | "root_not_found"
    | "provider"
    | "manifest"
    | "not_synced"
    | "busy"
    | "no_consent"
    | "refused"
    | "edit_model"
    | "login_required"
    | "cancelled"
    | "settings_damaged"
    | "internal";
  message: string;
};

/**
 * Whether the project lets its files go to the real notebook; `answered` is false until the person said yes or no,
 * `problem` tells why its consent file could not be read.
 */
export type ConsentState = { allowed: boolean; answered: boolean; problem: string | null };

/**
 * What came of marking the project's layers, or those of its new files, since it was opened; unless `marked`, the
 * layers follow from the folders in a project never marked, and the new files wait in a marked one. `needs_consent`
 * waits for the person's first answer about Claude Code.
 */
export type LayersMarking =
  | { state: "needs_consent" }
  | { state: "marked"; client: number; docs: number; code: number }
  | { state: "not_marked"; reason: string };

/**
 * What the window knows of the open project's knowledge in the notebook: `idle` before the first sync, `marking` while
 * Claude Code marks the layers, `syncing` while a sync runs (the window's own or the `Stop` hook's), `fresh` after a sync, `not_sent` without the notebook
 * consent, `failed` after a failed sync. `summary` and `finished_at` are of the last finished sync, `error` of the
 * failed one.
 */
export type KnowledgeStatus = {
  state: "idle" | "marking" | "syncing" | "fresh" | "not_sent" | "failed";
  summary: SyncSummary | null;
  error: CommandError | null;
  finished_at: string | null;
  /** The app could not repair the notebook login without a person; absent means it did not happen. */
  login_needed?: boolean;
  /** Absent when nothing was to be marked since the project was opened. */
  layers?: LayersMarking;
  /** Files that go to no package until their layer is marked, as of the last sync. */
  unmarked_files?: number;
};

export type FileLayer = "client" | "docs" | "code" | "none";

/** A file and its layer; `layer` and `by` are null while it waits for a mark, `folder` is where it lies. */
export type FileMark = { path: string; layer: FileLayer | null; by: "claude_code" | "person" | "folder" | null };

/** Every file a layer may be given to, those waiting for a mark first. */
export function projectLayers(root: string): Promise<FileMark[]> {
  return invoke<FileMark[]>("project_layers", { root });
}

/**
 * Keeps the person's word on the layer of these files, all of them or none; it is stronger than Claude Code's. A PDF
 * never becomes code: the core keeps it as technical documentation. Answers with all the layers anew.
 */
export function setFilesLayer(root: string, paths: string[], layer: FileLayer): Promise<FileMark[]> {
  return invoke<FileMark[]>("set_files_layer", { root, paths, layer });
}

/** Lets Claude Code try once more what it could not mark. */
export function markLayersAgain(root: string): Promise<void> {
  return invoke<void>("mark_layers_again", { root });
}

/** Opens the project in the window: syncs it at once and then after each quiet pause in its files. */
export function openProject(root: string): Promise<KnowledgeStatus> {
  return invoke<KnowledgeStatus>("open_project", { root });
}

export function knowledgeStatus(root: string): Promise<KnowledgeStatus> {
  return invoke<KnowledgeStatus>("knowledge_status", { root });
}

/** The accounts the app works through, read-only: logging in happens in a terminal. */
export type Accounts = {
  notebook: { state: "known"; email: string } | { state: "unknown" } | { state: "not_supported" };
  claude_code: { state: "found"; version: string } | { state: "missing" };
};

export function accounts(): Promise<Accounts> {
  return invoke<Accounts>("accounts");
}

/** The fake provider has no login: every login step answers this. */
type NoLogin = { state: "not_needed" };

/** The login as the server sees it, not as the saved cookies suggest. */
export type LoginCheck =
  | { state: "signed_in"; email: string | null }
  | { state: "expired" }
  | { state: "not_installed"; reason: string }
  | { state: "offline"; reason: string }
  | { state: "failed"; reason: string }
  | NoLogin;

/** A login restored without a person, through the saved browser profile. */
export type LoginRestore =
  | { state: "restored" }
  | { state: "google_signed_out" }
  | { state: "no_browser" }
  | { state: "offline"; reason: string }
  | { state: "failed"; reason: string }
  | NoLogin;

/** A login a person made through Chrome, confirmed by a check. */
export type LoginAttempt = { state: "done" } | { state: "not_done"; reason: string } | NoLogin;

export function checkLogin(): Promise<LoginCheck> {
  return invoke<LoginCheck>("check_login");
}

export function restoreLogin(): Promise<LoginRestore> {
  return invoke<LoginRestore>("restore_login");
}

export function logInNotebook(): Promise<LoginAttempt> {
  return invoke<LoginAttempt>("log_in_notebook");
}

/** The system folder picker; null when the person closes it without choosing. */
export async function pickFolder(): Promise<string | null> {
  const { open } = await import("@tauri-apps/plugin-dialog");
  const picked = await open({ directory: true, multiple: false });
  return typeof picked === "string" ? picked : null;
}

export function getConsent(root: string): Promise<ConsentState> {
  return invoke<ConsentState>("get_consent", { root });
}

/**
 * A consent over a damaged `.livingdocs.json` fails with `settings_damaged` and leaves the file; `replaceDamaged` is
 * the person's yes to setting it aside as `.livingdocs.damaged.json` (or the first free `.livingdocs.damaged-N.json`) and writing a new one. A refusal never asks.
 */
export function setConsent(root: string, allowed: boolean, replaceDamaged = false): Promise<ConsentState> {
  return invoke<ConsentState>("set_consent", { root, allowed, replaceDamaged });
}

/** The same for the edit model (Claude Code): a mark of its own, which the notebook's neither gives nor takes. */
export function getEditModelConsent(root: string): Promise<ConsentState> {
  return invoke<ConsentState>("get_edit_model_consent", { root });
}

export function setEditModelConsent(root: string, allowed: boolean, replaceDamaged = false): Promise<ConsentState> {
  return invoke<ConsentState>("set_edit_model_consent", { root, allowed, replaceDamaged });
}

/** The own folder shown now opens at the next start; the app keeps none of the test mode. */
export function rememberProject(root: string): Promise<void> {
  return invoke<void>("remember_project", { root });
}

export function defaultProjectRoot(): Promise<string | null> {
  return invoke<string | null>("default_project_root");
}

/** The test mode's project, unpacked on its first open. */
export function openTestProject(): Promise<string> {
  return invoke<string>("open_test_project");
}

/** The test project as it was built in, without the chats, media and manifest kept of it. */
export function resetTestProject(): Promise<string> {
  return invoke<string>("reset_test_project");
}

/** What runs now, in words; null when nothing does, so the mode and the reset may change. */
export function runningOperation(): Promise<string | null> {
  return invoke<string | null>("running_operation");
}

export function syncProject(root: string): Promise<SyncSummary> {
  return invoke<SyncSummary>("sync", { root });
}

export function lastBackgroundSync(root: string): Promise<BackgroundSync | null> {
  return invoke<BackgroundSync | null>("last_background_sync", { root });
}

export function getSettings(): Promise<Settings> {
  return invoke<Settings>("get_settings");
}

export function saveSettings(settings: Settings): Promise<void> {
  return invoke<void>("save_settings", { settings });
}

export function projectFiles(root: string): Promise<PackageFiles[]> {
  return invoke<PackageFiles[]>("project_files", { root });
}

export function notebookFreshness(root: string): Promise<Freshness> {
  return invoke<Freshness>("notebook_freshness", { root });
}

export function readDiscussion(root: string, chat: string): Promise<Discussion> {
  return invoke<Discussion>("discussion", { root, chat });
}

/** A question of a chat not answered: waiting while `error` is null, refused otherwise. */
export type ChatQuestion = { question: string; attached: Attachment[]; at: string; error: CommandError | null };

/**
 * The chat's question waiting or refused, for a panel that did not ask it; null once it is answered, so the discussion
 * read afterwards holds the answer. `at` is the time its remark is kept with.
 */
export function chatQuestion(root: string, chat: string): Promise<ChatQuestion | null> {
  return invoke<ChatQuestion | null>("chat_question", { root, chat });
}

/**
 * Asks the notebook with what is attached, the decisions of this chat and its last pairs as context, and keeps the
 * question and its answer in the chat; an archived chat comes back among the active.
 */
export function askInDiscussion(root: string, chat: string, question: string, attached: Attachment[]): Promise<ChatAnswer> {
  return invoke<ChatAnswer>("ask_in_discussion", { root, chat, question, attached });
}

/**
 * The notebook's summary of the project, the file it was saved in, relative to the project, and what to show beside
 * it, such as a notebook behind the project.
 */
export type ProjectSummary = { answer: ChatAnswer; warnings: string[]; path: string };

/**
 * Asks the notebook for the summary of the project, the latest mismatch report put into the discussion materials
 * first, and saves it as a file of the project; no chat hears of it.
 */
export function summarizeProject(root: string): Promise<ProjectSummary> {
  return invoke<ProjectSummary>("summarize_project", { root });
}

/**
 * What the project's summary or draft is doing now: uploading the discussion materials, waiting for the summary,
 * for the plan of the draft, for the intro of the file on disk or for section `number` of the plan's `of`, counted
 * from 1; last, for a summary, saving its file.
 */
export type DiscussionStep =
  | "materials"
  | "asking"
  | "planning"
  | "intro"
  | { section: { number: number; of: number } }
  | "saving";

/** The step of the project's summary or draft running now, null while none runs. */
export function discussionStep(root: string): Promise<DiscussionStep | null> {
  return invoke<DiscussionStep | null>("discussion_step", { root });
}

/**
 * Consecutive lines, without their endings, that a draft keeps, drops or brings. `old_start` and `new_start` are the
 * numbers, from 1, of the block's first line in the text before and after; a block one text has no lines of names the
 * line of that text it stands before.
 */
export type DiffBlock = { kind: "unchanged" | "removed" | "added"; old_start: number; new_start: number; lines: string[] };

/**
 * A document the notebook wrote from the discussion, shown before it is written: `base_hash` is the file's hash when it
 * was drafted, null while there was none; `diff` takes the file as it was to `text`, all added for a new one.
 */
export type DocumentDraft = {
  path: string;
  text: string;
  base_hash: string | null;
  diff: DiffBlock[];
  warnings: string[];
};

/**
 * Asks the notebook to write the document at `path` from the whole discussion: a new one, or the file there rewritten.
 * The discussion and the file's text go into the discussion materials first.
 */
export function draftDocument(root: string, chat: string, path: string): Promise<DocumentDraft> {
  return invoke<DocumentDraft>("draft_document", { root, chat, path });
}

/** The project's Markdown files a draft may rewrite, in order of their paths. */
export function draftableDocuments(root: string): Promise<string[]> {
  return invoke<string[]>("draftable_documents", { root });
}

/** Writes the draft into the project and marks the discussion; refused when the file changed since drafting. */
export function writeDraft(root: string, chat: string, draft: DocumentDraft): Promise<void> {
  return invoke<void>("write_draft", { root, chat, draft });
}

/**
 * An edit as the app checked it: `remark` is the number of the remark it rests on, `layer` null for a path outside the
 * project's documentation; a stale or refused one says why in `reason`. `overlaps` are the numbers of the fit edits of
 * the same file sharing characters with this one's fragment, none of which can be accepted with it.
 */
export type Edit = {
  number: number;
  path: string;
  layer: Layer | null;
  old_text: string;
  new_text: string;
  rationale: string;
  remark: number;
  overlaps: number[];
  diff: DiffBlock[];
} & ({ state: "fit" } | { state: "stale"; reason: string } | { state: "refused"; reason: string });

/** One run of the edit model: its checked edits, each file's hash as it was then, and what to warn of above them. */
export type EditProposal = {
  edits: Edit[];
  file_hashes: Record<string, string>;
  warnings: string[];
};

/** Asks the edit model for edits of the project from the whole discussion; writes nothing. */
export function proposeEdits(root: string, chat: string): Promise<EditProposal> {
  return invoke<EditProposal>("propose_edits", { root, chat });
}

/** What became of one edit of a proposal once the accepted were written; a dropped one says why. */
export type EditOutcome = { number: number } & (
  | { outcome: "written" | "rejected" | "undecided" }
  | { outcome: "dropped"; reason: string }
);

/** Every edit's outcome, how many fell each way, the line the discussion keeps, and what to warn of. */
export type EditsWritten = {
  edits: EditOutcome[];
  counts: { proposed: number; written: number; rejected: number; dropped: number };
  summary: string;
  warnings: string[];
};

/**
 * Writes the accepted edits of `proposal` into the project and keeps the outcome in the discussion; an edit neither
 * accepted nor rejected stays undecided. Neither commits nor syncs.
 */
export function writeEdits(
  root: string,
  chat: string,
  proposal: EditProposal,
  accepted: number[],
  rejected: number[],
): Promise<EditsWritten> {
  return invoke<EditsWritten>("write_edits", { root, chat, proposal, accepted, rejected });
}

/** Keeps `task` as the chat's next remark and asks the edit model for edits of the project from it; writes no file. */
export function proposeTaskEdits(root: string, chat: string, task: string): Promise<EditProposal> {
  return invoke<EditProposal>("propose_task_edits", { root, chat, task });
}

/** Ends the edit model's run for this folder, if one goes on; its `proposeEdits` then fails as cancelled. */
export function cancelEdits(root: string): Promise<void> {
  return invoke<void>("cancel_edits", { root });
}

/** What a creation the person may stop is making. */
export type CreationKind = "media" | "summary" | "draft" | "analysis";

/**
 * Stops the creation of `kind` running for the project, if one goes on: the command that runs it then fails with
 * `kind: "cancelled"` and the words the window tells over the chat.
 */
export function cancelCreation(root: string, kind: CreationKind): Promise<void> {
  return invoke<void>("cancel_creation", { root, kind });
}

/** The kinds of creation running for the project now, whichever window started them. */
export function creationsRunning(root: string): Promise<CreationKind[]> {
  return invoke<CreationKind[]>("creations_running", { root });
}

/** The draft the notebook finished for the chat that nobody wrote or closed yet: the app keeps it for the chat. */
export function finishedDraft(root: string, chat: string): Promise<DocumentDraft | null> {
  return invoke<DocumentDraft | null>("finished_draft", { root, chat });
}

/** A document that was not drafted: the file asked for and why. */
export type DraftFailure = { path: string; error: CommandError };

/** Why the chat's last draft failed, until the next one starts or `forgetDraft`, for a window reloaded meanwhile. */
export function draftFailure(root: string, chat: string): Promise<DraftFailure | null> {
  return invoke<DraftFailure | null>("draft_failure", { root, chat });
}

/** Why the project's last summary failed, until the next one starts, for a window opened or reloaded since. */
export function summaryFailure(root: string): Promise<CommandError | null> {
  return invoke<CommandError | null>("summary_failure", { root });
}

/** The finished draft of the chat, or the word of why there is none, was closed; the app forgets it. */
export function forgetDraft(root: string, chat: string): Promise<void> {
  return invoke<void>("forget_draft", { root, chat });
}

export function generateInfographic(root: string): Promise<InfographicImage> {
  return invoke<InfographicImage>("infographic", { root });
}

export function generatePodcast(root: string): Promise<MediaFile> {
  return invoke<MediaFile>("podcast", { root });
}

export function generateVideo(root: string): Promise<MediaFile> {
  return invoke<MediaFile>("video", { root });
}

export function mediaState(root: string): Promise<MediaState> {
  return invoke<MediaState>("media_state", { root });
}

/** What is generated for the project now and at which stage; reads no media file, so it is cheap to ask each second. */
export function mediaGenerating(root: string): Promise<MediaGenerating | null> {
  return invoke<MediaGenerating | null>("media_generating", { root });
}

export function mediaFailure(root: string): Promise<MediaFailure | null> {
  return invoke<MediaFailure | null>("media_failure", { root });
}

export function mediaSupported(): Promise<boolean> {
  return invoke<boolean>("media_supported");
}

export type FeedKind = "infographic" | "podcast" | "video" | "report" | "summary" | "document";

/**
 * One thing made in the project. `path` is a media file's own path on disk (played through the asset protocol), or
 * the file's path relative to the project; `at` is when it was made (RFC 3339, local time); `chat` is the chat a
 * summary or a document came from while that chat is there; `size` is the file's length in bytes, left out when it
 * cannot be read.
 */
export type FeedItem = {
  kind: FeedKind;
  path: string;
  at: string;
  chat: string | null;
  deletable: boolean;
  size?: number;
};

/** A plain file of a folder; `size` is left out when it cannot be read. */
export type FolderFile = { name: string; size?: number };

/** The folder a thing of the feed lies in: its full path and its plain files by name. */
export type FeedFolder = { path: string; files: FolderFile[] };

/** Everything made in the project, newest first, read anew from disk each time. */
export function projectFeed(root: string): Promise<FeedItem[]> {
  return invoke<FeedItem[]>("project_feed", { root });
}

/** Deletes media from the app's data, or a report's, summary's or document's file from the project. */
export function deleteFeedItem(root: string, kind: FeedKind, path: string): Promise<void> {
  return invoke<void>("delete_feed_item", { root, kind, path });
}

/**
 * Renames the file of a thing of the feed to `name` with its extension kept, in its own folder, and gives its new path;
 * the chats naming it follow. A bad or taken name is refused with the reason, worded for the person.
 */
export function renameFeedItem(root: string, kind: FeedKind, path: string, name: string): Promise<string> {
  return invoke<string>("rename_feed_item", { root, kind, path, name });
}

/** The folder of a thing of the feed, refused for anything the feed does not hold. */
export function feedFolder(root: string, kind: FeedKind, path: string): Promise<FeedFolder> {
  return invoke<FeedFolder>("feed_folder", { root, kind, path });
}

/** A summary of the feed, whole; a report is shown by `compareReport`. */
export function openCreated(root: string, kind: FeedKind, path: string): Promise<DocumentView> {
  return invoke<DocumentView>("open_created", { root, kind, path });
}

/** Normalizes an invoke rejection: a serialized CommandError or anything else. */
export function errorMessage(error: unknown): string {
  if (typeof error === "object" && error !== null && "message" in error) {
    return String((error as CommandError).message);
  }
  return String(error);
}

/** Whether an invoke rejection is a serialized CommandError of the given kind. */
export function isCommandError(error: unknown, kind: CommandError["kind"]): boolean {
  return typeof error === "object" && error !== null && (error as CommandError).kind === kind;
}

/** The podcast as the tray shows it: the tooltip the window built and whether it is paused. */
export type TrayPodcast = { tooltip: string; paused: boolean };

/** What the tray's menu asks of the podcast. */
export type TrayPodcastAction = "toggle" | "back" | "forward";

/** Hides the window to the tray, with an icon told how the podcast stands. */
export function hideToTray(podcast: TrayPodcast): Promise<void> {
  return invoke<void>("hide_to_tray", { podcast });
}

/** How the podcast stands now; the app drops it while the window is not in the tray. */
export function trayPodcastState(podcast: TrayPodcast): Promise<void> {
  return invoke<void>("tray_podcast_state", { podcast });
}

/**
 * Hears that the app is about to close, by its cross or from the tray, and keeps it open: only `closeApp` closes it then.
 * Resolves to the function that stops hearing it, after which the app closes by itself again.
 */
export async function onAppClosing(handler: () => void): Promise<() => void> {
  return getCurrentWindow().onCloseRequested((event) => {
    event.preventDefault();
    handler();
  });
}

/** Closes the app at once, asking nothing. */
export function closeApp(): Promise<void> {
  return getCurrentWindow().destroy();
}

/** Loads the window's page anew, dropping everything it holds. */
export function reloadWindow(): void {
  window.location.reload();
}

/** Brings the window back to the person, from the tray too. */
export function showWindow(): Promise<void> {
  return invoke<void>("show_window");
}

/** Hears the tray's menu; resolves to the function that stops hearing it. */
export function onTrayPodcast(handler: (action: TrayPodcastAction) => void): Promise<() => void> {
  return listen<TrayPodcastAction>("tray-podcast", (event) => handler(event.payload));
}
