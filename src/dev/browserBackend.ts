import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";

import { CANCELLED_TEXT } from "../feedActions";

import type {
  Accounts,
  AnswerSource,
  Attachment,
  ChatAnswer,
  ChatEntry,
  Citation,
  CommandError,
  ConsentState,
  CreationKind,
  CreationStage,
  Decision,
  DiffBlock,
  DiscussionStep,
  DocumentDraft,
  DocumentSource,
  DocumentView,
  EditOutcome,
  EditProposal,
  EditsWritten,
  FeedFolder,
  FeedItem,
  FeedKind,
  FileProblem,
  FileProblems,
  FileLayer,
  FileMark,
  InfographicImage,
  KnowledgeStatus,
  MediaFile,
  MediaGenerating,
  MediaKind,
  PackageFiles,
  Mismatch,
  OriginalVersion,
  Place,
  Remark,
  ReportComparison,
  SavedReport,
  SaveOutcome,
  Settings,
  SyncSummary,
  Verdict,
} from "../api";

const DEMO_REQUEST_PATH = "docs/client/features/F-002-regular-guest-discount.md";
const DEMO_REQUEST = [
  "# F-002. Скидка постоянным гостям",
  "",
  "> [!IMPORTANT]",
  "> **Зачем мне это:** постоянные гости — основа кофейни, я хочу их благодарить.",
  "",
  "- **Статус:** в работе",
  "- **Источник:** [письмо заказчика](../originals/letter.md), [созвон](../meetings/kickoff.md)",
  "",
  "## Требования",
  "",
  "| ID | Требование |",
  "|---|---|",
  "| **REQ-004** | Постоянный гость — тот, у кого уже было **пять заказов**; скидка действует с шестого заказа |",
  "| **REQ-005** | Постоянный гость получает скидку 10% на весь заказ |",
  "",
  "## Как я пойму, что готово",
  "",
  "- [ ] **ACC-03.** Пятый заказ гостя — без скидки, шестой — дешевле на 10%.",
  "- [ ] **ACC-04.** Новый гость скидку не получает.",
  "",
].join("\n");
const DEMO_DISCOUNT_PATH = "src/discount.ts";
const DEMO_DISCOUNT = [
  "// Discount for regular guests.",
  "",
  "const REGULAR_AFTER_ORDERS = 3;",
  "const REGULAR_DISCOUNT = 0.15;",
  "",
  "export function discountFor(previousOrders: number, sum: number): number {",
  "  if (previousOrders < REGULAR_AFTER_ORDERS) return 0;",
  "  if (sum < 0) throw new Error(\"Сумма меньше нуля\";",
  "  return Math.round(sum * REGULAR_DISCOUNT);",
  "}",
  "",
].join("\n");

/** A long file of the demo, its cited sentence far below the first screen. */
const DEMO_SYNC_PATH = "crates/livingdocs-core/src/sync.rs";
const DEMO_SYNC_QUOTE = "Синхронизация запускается после тихой паузы в файлах проекта.";
const DEMO_SYNC = [
  "//! Brings the notebook in line with the packages of the project.",
  "",
  ...Array.from({ length: 30 }, (_, step) => [`pub fn step_${step + 1}(packages: &[Package]) -> usize {`, `    packages.len() + ${step + 1}`, "}", ""]).flat(),
  `/// ${DEMO_SYNC_QUOTE}`,
  "pub fn sync(project: &Project) -> Result<Summary, SyncError> {",
  "    let packages = compose(project);",
  "    upload(&packages)",
  "}",
  "",
  ...Array.from({ length: 10 }, (_, step) => [`pub fn after_${step + 1}(summary: &Summary) -> bool {`, "    summary.is_fresh()", "}", ""]).flat(),
].join("\n");

const DEMO_BRIEF_PATH = "docs/client/originals/brief.md";
const DEMO_BRIEF = "# Бриф\n\nПостоянным гостям — скидка 10% на весь заказ.\n";

const DEMO_ACCESS_PATH = "docs/access.md";
const DEMO_ACCESS = "# Доступ к кассе\n\npassword: hunter2!\n\nПароль меняем каждый месяц. Смотрите [план](plan.md).\n";

/** Files badly aligned, one of each language Shift+Alt+F knows; the script of the last one has a mistake. */
const DEMO_CROOKED: Record<string, string> = {
  "docs/crooked.md": "# Кофейня\n\n| ID | Требование |\n|--|--|\n| **REQ-004** | Постоянный гость — тот, у кого уже было пять заказов |\n| REQ-5 | Скидка 10% |\n",
  "src/crooked.ts": "const  prices:number[] = [1,2 ,3]\nif(prices.length>2){ console.log( 'много' ) }\n",
  "src/crooked.js": "function total(a,b){return a+b}\n",
  "src/crooked.css": ".menu{color:red;margin:0 }\n.menu a{ padding:4px}\n",
  "src/crooked.json": '{"name":"кофейня",\n     "tables":[1,2,3]}\n',
  "src/Crooked.vue": '<template><p>{{ total  }}</p></template>\n<script setup lang="ts">\nconst  total = 1\n</script>\n<style>\np{color:red}\n</style>\n',
  "src/Broken.vue": '<template><p>{{ total  }}</p></template>\n<script setup lang="ts">\nconst total = sum(1;\n</script>\n',
};

/** Stands in for the app's cutting of lines like a secret out of what is only read. */
const cutSecrets = (text: string) => text.replace(/^.*(?:password|api_key|token)\s*[:=].*$/gim, "[строка вырезана: похожа на секрет]");

/** Lines of the demo's code whose bracket is not closed, told as the parser tells a missing symbol; checked by itself alone. */
function demoBrackets(text: string): FileProblem[] {
  let start = 0;
  return text.split("\n").flatMap((line, index) => {
    const from = start;
    start += line.length + 1;
    const open = line.split("(").length - line.split(")").length;
    const statement = /^(.*?)[;{]?\s*$/.exec(line)![1].trimEnd();
    if (open <= 0 || statement === "") return [];
    const word = statement.lastIndexOf(" ") + 1;
    return [
      {
        source: "syntax" as const,
        severity: "error" as const,
        title: "Ожидалось «)»",
        text: "Этот символ нужен сразу после подчёркнутого.",
        spots: [{ page: null, line: index + 1, from: from + word, to: from + statement.length }],
        sides: [],
        missing: ")",
      },
    ];
  });
}

/** The problems of the demo's request and code, one of every kind, as `text` reads now; brackets alone in other code. */
function demoProblems(path: string, text: string): FileProblems {
  const spots = (quote: string) => {
    const from = text.indexOf(quote);
    return from < 0 ? [] : [{ page: null, line: text.slice(0, from).split("\n").length, from, to: from + quote.length }];
  };
  const orders: FileProblem["sides"] = [
    { layer: "client", path: DEMO_REQUEST_PATH, page: null, line: 13, quote: "тот, у кого уже было пять заказов; скидка действует с шестого заказа", found: true },
    { layer: "client", path: DEMO_REQUEST_PATH, page: null, line: 14, quote: "Постоянный гость получает скидку 10% на весь заказ", found: true },
    { layer: "code", path: DEMO_DISCOUNT_PATH, page: null, line: 3, quote: "const REGULAR_AFTER_ORDERS = 3;", found: true },
    { layer: "code", path: DEMO_DISCOUNT_PATH, page: null, line: 4, quote: "const REGULAR_DISCOUNT = 0.15;", found: true },
  ];
  const share: FileProblem["sides"] = [
    { layer: "client", path: DEMO_REQUEST_PATH, page: null, line: 14, quote: "Постоянный гость получает скидку 10% на весь заказ", found: true },
    { layer: "tech_docs", path: "docs/architecture.md", page: null, line: 16, quote: "Постоянный гость получает скидку 5% на весь заказ.", found: true },
  ];
  const mismatch = (quotes: string[], told: string, sides: FileProblem["sides"]): FileProblem => ({
    source: "analysis",
    severity: "error",
    title: "Слои говорят разное",
    text: told,
    spots: quotes.flatMap(spots),
    sides,
    missing: null,
  });
  /** As the app tells them: a place that is there no longer is a warning of its own. */
  const told = (problems: FileProblem[], quotes: string[]): FileProblem[] => [
    ...problems.filter(({ source, title, spots }) => source !== "analysis" || title !== "Слои говорят разное" || spots.length > 0),
    ...quotes
      .filter((quote) => !text.includes(quote))
      .map((quote): FileProblem => ({
        source: "analysis",
        severity: "warning",
        title: "Место изменилось после сверки",
        text: `Было: «${quote}». Запустите сверку заново.`,
        spots: [],
        sides: [],
        missing: null,
      })),
  ];
  const toldOrders = "Заказчик просил скидку 10% с шестого заказа, а код даёт 15% уже с четвёртого.";
  const toldShare = "Заказчик даёт постоянному гостю скидку 10%, а в архитектуре записано 5%.";
  if (path === DEMO_REQUEST_PATH) {
    const regular = "тот, у кого уже было **пять заказов**; скидка действует с шестого заказа";
    const discount = "Постоянный гость получает скидку 10% на весь заказ";
    const link = spots("[письмо заказчика](../originals/letter.md)");
    return {
      text,
      notes: [],
      problems: [
        ...link.map((spot): FileProblem => ({
          source: "link",
          severity: "warning",
          title: "Ссылка ведёт в никуда",
          text: "Файла «../originals/letter.md» нет в проекте.",
          spots: [spot],
          sides: [],
          missing: null,
        })),
        ...told([mismatch([regular, discount], toldOrders, orders), mismatch([discount], toldShare, share)], [regular, discount]),
        {
          source: "analysis",
          severity: "warning",
          title: "Место изменилось после сверки",
          text: "Было: «Скидка не суммируется с акциями». Запустите сверку заново.",
          spots: [],
          sides: [],
          missing: null,
        },
      ],
    };
  }
  if (path === DEMO_DISCOUNT_PATH) {
    const quotes = ["const REGULAR_AFTER_ORDERS = 3;", "const REGULAR_DISCOUNT = 0.15;"];
    return { text, notes: [], problems: [...told([mismatch(quotes, toldOrders, [...orders].reverse())], quotes), ...demoBrackets(text)] };
  }
  if (path === DEMO_ACCESS_PATH) {
    const dead = spots("[план](plan.md)").map((spot): FileProblem => ({
      source: "link",
      severity: "warning",
      title: "Ссылка ведёт в никуда",
      text: "Файла «plan.md» нет в проекте.",
      spots: [spot],
      sides: [],
      missing: null,
    }));
    return { text, problems: dead, notes: [] };
  }
  return { text, problems: /\.(ts|tsx|rs)$/.test(path) ? demoBrackets(text) : [], notes: [] };
}

/** The word standing on a mismatch in a chat: the last one, the same mismatch told by its words. */
function demoVerdict(remarks: Remark[], { text }: Mismatch): Verdict | undefined {
  return remarks.filter((remark) => remark.decision?.mismatch.text === text).pop()?.decision?.verdict;
}

function demoSentence({ mismatch, verdict }: Decision): string {
  const right = { client: "верно у заказчика", tech_docs: "верно в технической документации", code: "верно в коде" };
  const word = verdict.by === "layer" ? right[verdict.layer] : `должно быть так: ${verdict.text}`;
  return `Договорённость: ${mismatch.text.replace(/\.$/, "")} — ${word}`;
}

/** The remarks as the app reads them: each decision a later one stands in for marked, each mismatch with its word. */
function demoRemarks(remarks: Remark[]): Remark[] {
  return remarks.map((remark, index) => {
    const same = (later: Remark) => later.decision?.mismatch.text === remark.decision?.mismatch.text;
    return {
      ...remark,
      ...(remark.decision && remarks.slice(index + 1).some(same) ? { replaced: true } : {}),
      ...(remark.mismatches
        ? { mismatches: remark.mismatches.map(({ mismatch }) => ({ mismatch, verdict: demoVerdict(remarks, mismatch) })) }
        : {}),
    };
  });
}

/** The report of the coffee shop, its eight items gathered into four mismatches as the app gathers them. */
function demoComparison(path: string, remarks: Remark[] = []): ReportComparison {
  const packages = { client: "Документация заказчика", tech_docs: "Обзор проекта", code: "Код: src" } as const;
  const at = (layer: Place["layer"], file: string, line: number, cited_text: string): Place => ({
    layer,
    package: packages[layer],
    path: file,
    line_from: line,
    line_to: line,
    cited_text,
    footnotes: [1],
  });
  const payment = "docs/client/features/F-003-payment.md";
  const cash = 'export type Payment = { orderId: number; method: "cash"; amount: number; change: number };';
  const mismatches: Mismatch[] = [
    {
      kind: "contradiction",
      text: "Заказчик просил скидку 10% с шестого заказа, а код даёт 15% уже с четвёртого.",
      places: [
        at("client", DEMO_REQUEST_PATH, 20, "Постоянный гость — тот, у кого уже было пять заказов; скидка действует с шестого заказа"),
        at("client", DEMO_REQUEST_PATH, 21, "Постоянный гость получает скидку 10% на весь заказ"),
        at("tech_docs", "docs/architecture.md", 16, "Постоянный гость получает скидку 5% на весь заказ."),
        at("code", DEMO_DISCOUNT_PATH, 3, "const REGULAR_AFTER_ORDERS = 3;"),
        at("code", DEMO_DISCOUNT_PATH, 4, "const REGULAR_DISCOUNT = 0.15;"),
      ],
      silent: [],
    },
    {
      kind: "unimplemented",
      text: "Оплаты картой через терминал в коде нет: оплата принимается только наличными.",
      places: [
        at("client", payment, 21, "Оплата картой через терминал у стойки"),
        at("tech_docs", "docs/architecture.md", 17, "Оплата принимается наличными и картой."),
        at("code", "src/payment.ts", 5, cash),
      ],
      silent: [],
    },
    {
      kind: "out_of_scope",
      text: "Заказчик вынес доставку за рамки, а в коде есть доставка с платой за километры.",
      places: [
        at("client", "docs/client/project.md", 24, "У кофейни нет курьеров, гости забирают заказ сами"),
        at("code", "src/delivery.ts", 9, "export function deliver(order: Order, address: string, distanceKm: number): Delivery {"),
      ],
      silent: [],
    },
    {
      kind: "unrequested",
      text: "В коде есть чаевые бариста, о которых заказчик не просил.",
      places: [
        at("code", "src/tips.ts", 3, "export function withTip(total: number, percent: number): number {"),
        at("tech_docs", "docs/architecture.md", 12, "| `payment` | Оплата заказа |"),
      ],
      silent: ["client"],
    },
  ];
  return {
    path,
    report: { started_at: localRfc3339(new Date(hoursAgo(2))), commit: "1dbd8b8c0ffee00", pairs: [] },
    files: [],
    places_now: [],
    mismatches: mismatches.map((mismatch) => ({
      mismatch,
      verdict: demoVerdict(remarks, mismatch) ?? null,
      places_now: mismatch.places.map(({ line_from, line_to }) => ({ state: "found", file: 0, line_from, line_to, mark_from: 0, mark_to: 1, moved_from: null })),
    })),
  };
}

/**
 * Dev-only: an in-memory backend for `vite dev` in a browser, so the window can be opened and checked without Tauri.
 * URL parameters pick a scenario: `mode=normal`, `consent=unasked|refused|given|damaged` (the notebook's; `damaged` is
 * an unreadable `.livingdocs.json`), `claude=unasked|refused|given|damaged`, `sync=fail`, `layers=unmarked` (marked on opening, once Claude Code may read the
 * project), `layers=waiting` (marked, but two new files could not be until «Повторить»), `login=missing` (no `notebooklm`:
 * the window goes on without the notebook). Imported by `main.tsx` only under `import.meta.env.DEV`.
 */

const ROOT = "D:\\demo\\LivingDocs";
const OTHER_ROOT = "D:\\demo\\Other";
const TEST_ROOT = "D:\\demo\\test-project";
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
  { name: "Обзор проекта", kind: "docs", state: "in_notebook", files: ["README.md", "docs/architecture.md", DEMO_ACCESS_PATH, "docs/crooked.md"] },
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
    files: ["docs/client/project.md", DEMO_REQUEST_PATH, "docs/client/features/F-004-new-interface.md", DEMO_BRIEF_PATH],
    left_out: ["docs/client/originals/scan.pdf"],
  },
  {
    name: "Код: crates",
    kind: "code",
    state: "in_notebook",
    files: ["crates/livingdocs-core/src/sync.rs", "crates/livingdocs-core/src/composer.rs"],
  },
  { name: "Код: src", kind: "code", state: "in_notebook", files: ["src/Shell.tsx", "src/ChatPanel.tsx", DEMO_DISCOUNT_PATH, ...Object.keys(DEMO_CROOKED).filter((path) => path.startsWith("src/"))] },
];

function consentFrom(value: string | null, fallback: ConsentState): ConsentState {
  if (value === "unasked") return { allowed: false, answered: false, problem: null };
  if (value === "refused") return { allowed: false, answered: true, problem: null };
  if (value === "given") return { allowed: true, answered: true, problem: null };
  if (value === "damaged") return { allowed: false, answered: true, problem: DAMAGED_PROBLEM };
  return fallback;
}

const DAMAGED_PROBLEM =
  "Файл .livingdocs.json не читается: expected value at line 1 column 1 — отправка не разрешена";

/** A consent over a damaged settings file is refused until the person agrees to replace it, as the backend does. */
function consentWritten(current: ConsentState, allowed: unknown, replaceDamaged: unknown): ConsentState {
  if (allowed === true && replaceDamaged !== true && current.problem === DAMAGED_PROBLEM) {
    throw { kind: "settings_damaged", message: "Файл .livingdocs.json повреждён: expected value at line 1 column 1" };
  }
  return { allowed: allowed as boolean, answered: true, problem: null };
}

function loadSettings(params: URLSearchParams): Settings {
  let stored: Partial<Settings> = {};
  try {
    stored = JSON.parse(localStorage.getItem(SETTINGS_KEY) ?? "{}") as Partial<Settings>;
  } catch {
    stored = {};
  }
  const mode = params.get("mode") === "normal" ? "normal" : stored.mode === "normal" ? "normal" : "test";
  return { mode, notebooklm_path: stored.notebooklm_path ?? null, theme: stored.theme ?? "system" };
}

/** RFC 3339 in the machine's local time with its offset, as the app's core writes times. */
function localIso(date: Date): string {
  const pad = (value: number) => String(Math.trunc(Math.abs(value))).padStart(2, "0");
  const offset = -date.getTimezoneOffset();
  const sign = offset >= 0 ? "+" : "-";
  return (
    `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}` +
    `T${pad(date.getHours())}:${pad(date.getMinutes())}:${pad(date.getSeconds())}` +
    `${sign}${pad(offset / 60)}:${pad(offset % 60)}`
  );
}

function now(): string {
  return localIso(new Date());
}

const TITLE_CHARS = 40;
const NEW_CHAT_TITLE = "Новый чат";
const CHANGED_FILES = ["src/ChatPanel.tsx", "CONTEXT.md"];

/** A chat as the browser backend keeps it: `title` is its own name, null while it takes the first question's. */
type StoredChat = { id: string; title: string | null; created_at: string; archived: boolean; remarks: Remark[] };

/** The first question cut to about 40 characters at a word boundary, as the app names a chat. */
function titleFrom(question: string): string {
  const text = question.trim().replace(/\s+/g, " ");
  if (text.length <= TITLE_CHARS) return text;
  const cut = text.slice(0, TITLE_CHARS);
  const space = cut.lastIndexOf(" ");
  return (space > 0 ? cut.slice(0, space) : cut).trimEnd();
}

function chatTitle(chat: StoredChat): string {
  const first = chat.remarks.find((remark) => remark.kind === "question");
  return chat.title ?? (first ? titleFrom(first.text) : NEW_CHAT_TITLE);
}

function toEntry(chat: StoredChat): ChatEntry {
  const last = chat.remarks[chat.remarks.length - 1];
  return { id: chat.id, title: chatTitle(chat), created_at: chat.created_at, last_at: last?.at ?? chat.created_at, archived: chat.archived };
}

const SYNC_SOURCE: AnswerSource = {
  number: 1,
  path: "crates/livingdocs-core/src/sync.rs",
  package: "Код: crates",
  kind: "code",
  lines: [{ from: 40, to: 72 }],
  footnotes: [1, 2],
};
const ARCHITECTURE_SOURCE: AnswerSource = {
  number: 2,
  path: "docs/architecture.md",
  package: "Обзор проекта",
  kind: "docs",
  lines: [{ from: 12, to: 20 }],
  footnotes: [3],
};
const GLOSSARY_SOURCE: AnswerSource = {
  number: 3,
  path: null,
  package: "Глоссарий домена",
  kind: "docs",
  lines: [],
  footnotes: [4],
};
const DEMO_SOURCES: AnswerSource[] = [SYNC_SOURCE, ARCHITECTURE_SOURCE, GLOSSARY_SOURCE];
const PACKAGE_SOURCE: AnswerSource = {
  number: 1,
  path: "CONTEXT.md",
  package: "Глоссарий домена",
  kind: "docs",
  lines: [{ from: 5, to: 9 }],
  footnotes: [1],
};

const citationOf = (source: AnswerSource, cited_text: string): Citation => ({
  number: source.number,
  package: source.package,
  kind: source.kind,
  commit: "abc1234",
  built_at: "2026-12-09 10:00 +02:00",
  cited_text,
  page: null,
});

const DEMO_CITATIONS: Citation[] = [
  citationOf(SYNC_SOURCE, DEMO_SYNC_QUOTE),
  citationOf(ARCHITECTURE_SOURCE, "Ядро на Rust, блокнот через notebooklm-py."),
  citationOf(GLOSSARY_SOURCE, "Пакет — набор файлов одного вида, который уходит в блокнот целиком."),
];

const DEMO_ANSWER =
  "Синхронизация идёт после тихой паузы в файлах [1] и по кнопке в шапке [1]. Устройство описано в архитектуре [2], а термины — в глоссарии [3].";

function demoAnswer(): ChatAnswer {
  return { answer: DEMO_ANSWER, citations: DEMO_CITATIONS, sources: DEMO_SOURCES };
}

function atLocal(daysAgo: number, hour: number, minute: number): string {
  const date = new Date();
  return localIso(new Date(date.getFullYear(), date.getMonth(), date.getDate() - daysAgo, hour, minute));
}

/** Two chats with a history, one of them from yesterday, so the list shows its day groups. */
function seededChats(): StoredChat[] {
  const earlier = atLocal(1, 15, 30);
  const today = localIso(new Date(Date.now() - 5 * 60 * 1000));
  return [
    {
      id: "1",
      title: null,
      created_at: earlier,
      archived: false,
      remarks: [
        { kind: "question", text: "Что такое пакет в LivingDocs?", citations: [], at: earlier },
        {
          kind: "answer",
          text: "Пакет — набор файлов одного вида, который уходит в блокнот целиком [1].",
          citations: [citationOf(PACKAGE_SOURCE, "Пакет — набор файлов одного вида, который уходит в блокнот целиком.")],
          at: earlier,
          sources: [PACKAGE_SOURCE],
        },
      ],
    },
    {
      id: "2",
      title: null,
      created_at: today,
      archived: false,
      remarks: [
        { kind: "question", text: "Как синхронизируется проект?", citations: [], at: today },
        { kind: "answer", text: DEMO_ANSWER, citations: DEMO_CITATIONS, at: today, sources: DEMO_SOURCES },
      ],
    },
  ];
}

const pause = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

const MEDIA_STAGE_MS = 4000;
const DRAFT_MS = 3000;
const STOP_POLL_MS = 100;
/** What the app says of media stopped while it was saved: generated whole, it stays in the notebook. */
const KEPT_READY: Record<MediaKind, string> = {
  infographic: `${CANCELLED_TEXT}, инфографика осталась в блокноте`,
  podcast: `${CANCELLED_TEXT}, подкаст остался в блокноте`,
  video: `${CANCELLED_TEXT}, видео осталось в блокноте`,
};
const MEDIA_STAGES: CreationStage[] = ["sending", "generating", "saving"];
const SUMMARY_STEP_MS = 3000;
const MEDIA_DIR = "C:\\demo\\AppData\\media\\demo";
const MEDIA_EXT: Record<MediaKind, string> = { infographic: "png", podcast: "m4a", video: "mp4" };
const TINY_PNG =
  "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";

const two = (value: number) => String(value).padStart(2, "0");

/** RFC 3339 in the window's own zone, as the app writes the times of the feed. */
function localRfc3339(date: Date): string {
  const offset = -date.getTimezoneOffset();
  const sign = offset >= 0 ? "+" : "-";
  const zone = `${sign}${two(Math.floor(Math.abs(offset) / 60))}:${two(Math.abs(offset) % 60)}`;
  const day = `${date.getFullYear()}-${two(date.getMonth() + 1)}-${two(date.getDate())}`;
  return `${day}T${two(date.getHours())}:${two(date.getMinutes())}:${two(date.getSeconds())}${zone}`;
}

const DEMO_PARAGRAPH =
  "Демонстрационный абзац браузерного режима: он нужен, чтобы у документа была длина, оглавление вело к разделам, а вкладка помнила прокрутку.";

/** The feed's document in the browser mode: long enough to scroll, with headings for its outline. */
const DECISION_DEMO = [
  "# Решение: ядро на Rust",
  ...["Контекст", "Варианты", "Решение", "Последствия", "Риски"].flatMap((section) => [
    `## ${section}`,
    ...Array.from({ length: 5 }, (_, index) => `${section}, абзац ${index + 1}. ${DEMO_PARAGRAPH}`),
    `### ${section}: подробности`,
    `- **Пункт** про ${section.toLowerCase()}\n- Ещё пункт с \`кодом\``,
  ]),
  "## Сборка",
  "```bash\n# установка\nnpm ci\nnpm run tauri build\n```",
  "| Вариант | Скорость | Риск |\n|---|---|---|\n| Rust | высокая | `unsafe` |\n| Node | средняя | память |",
  "> Решение принято голосованием команды.",
].join("\n\n");

const DEMO_SUMMARY = [
  "# Сводка проекта",
  "- Составлена: 2026-12-23 08:37 +02:00",
  "## Что просили",
  "- Скидку 10% постоянным гостям с шестого заказа.\n- Доставку заказчик вынес за рамки.",
  "## Что сделано",
  "- Код считает скидку и принимает наличные.",
  "## Что расходится",
  "- Скидка: 10%, 5% и 15%.\n- Оплаты картой в коде нет.",
  "## Что дальше",
  "1. Согласовать скидку. 10%, 5% или 15%: слои говорят разное.\n2. Добавить оплату картой. Её ждут и заказчик, и архитектура, а в коде её нет.",
].join("\n\n");

/** The files the browser mode has a real text for. */
const DEMO_TEXTS: Record<string, string> = {
  "docs/decision.md": DECISION_DEMO,
  [DEMO_REQUEST_PATH]: DEMO_REQUEST,
  [DEMO_DISCOUNT_PATH]: DEMO_DISCOUNT,
  ...DEMO_CROOKED,
  [DEMO_ACCESS_PATH]: DEMO_ACCESS,
  [DEMO_SYNC_PATH]: DEMO_SYNC,
  [DEMO_BRIEF_PATH]: DEMO_BRIEF,
};

/** A stand-in for the file's SHA-256: the browser mode only needs it to change with the text. */
function demoHash(text: string): string {
  let hash = 5381;
  for (let at = 0; at < text.length; at++) hash = (hash * 33 + text.charCodeAt(at)) >>> 0;
  return `demo-${hash.toString(16)}-${text.length}`;
}

/** A plain line diff for the browser mode: the lines both keep at the start and the end, the middle removed and added. */
function demoDiff(before: string, after: string): DiffBlock[] {
  const old = before.split("\n");
  const now = after.split("\n");
  let start = 0;
  while (start < old.length && start < now.length && old[start] === now[start]) start++;
  let end = 0;
  while (end < old.length - start && end < now.length - start && old[old.length - 1 - end] === now[now.length - 1 - end]) end++;
  const blocks: DiffBlock[] = [
    { kind: "unchanged", old_start: 1, new_start: 1, lines: old.slice(0, start) },
    { kind: "removed", old_start: start + 1, new_start: start + 1, lines: old.slice(start, old.length - end) },
    { kind: "added", old_start: old.length - end + 1, new_start: start + 1, lines: now.slice(start, now.length - end) },
    { kind: "unchanged", old_start: old.length - end + 1, new_start: now.length - end + 1, lines: old.slice(old.length - end) },
  ];
  return blocks.filter((block) => block.lines.length > 0);
}

/** The edits the browser mode proposes: one of the client's brief, one of code, one overlapping the first, one stale. */
const DEMO_PROPOSAL: EditProposal = {
  edits: [
    {
      number: 1,
      path: "docs/client/features/F-002-regular-guest-discount.md",
      layer: "client",
      old_text: "| **REQ-004** | Постоянный гость — тот, у кого уже было пять заказов; скидка действует с шестого заказа |",
      new_text:
        "| **REQ-004** | Постоянный гость — тот, у кого уже было пять заказов; скидка действует с шестого заказа и не суммируется с акциями |",
      rationale: "Уточнили, что скидка не суммируется с акциями",
      remark: 4,
      diff: [
        { kind: "unchanged", old_start: 18, new_start: 18, lines: ["| ID | Требование |", "|---|---|"] },
        {
          kind: "removed",
          old_start: 20,
          new_start: 20,
          lines: ["| **REQ-004** | Постоянный гость — тот, у кого уже было пять заказов; скидка действует с шестого заказа |"],
        },
        {
          kind: "added",
          old_start: 21,
          new_start: 20,
          lines: [
            "| **REQ-004** | Постоянный гость — тот, у кого уже было пять заказов; скидка действует с шестого заказа и не суммируется с акциями |",
          ],
        },
        { kind: "unchanged", old_start: 21, new_start: 21, lines: ["| **REQ-005** | Постоянный гость получает скидку 10% на весь заказ |"] },
      ],
      overlaps: [3],
      state: "fit",
    },
    {
      number: 2,
      path: "src/discount.rs",
      layer: "code",
      old_text: "    if orders >= REGULAR_AFTER {",
      new_text: "    if orders >= REGULAR_AFTER && !total.has_promo() {",
      rationale: "Скидку не даём, если в заказе уже есть акция",
      remark: 4,
      diff: [
        { kind: "unchanged", old_start: 6, new_start: 6, lines: ["", "pub fn discount(orders: u32, total: Money) -> Money {"] },
        { kind: "removed", old_start: 8, new_start: 8, lines: ["    if orders >= REGULAR_AFTER {"] },
        { kind: "added", old_start: 9, new_start: 8, lines: ["    if orders >= REGULAR_AFTER && !total.has_promo() {"] },
        { kind: "unchanged", old_start: 9, new_start: 9, lines: ["        total.percent(DISCOUNT_PERCENT)", "    } else {"] },
      ],
      overlaps: [],
      state: "fit",
    },
    {
      number: 3,
      path: "docs/client/features/F-002-regular-guest-discount.md",
      layer: "client",
      old_text: "скидка действует с шестого заказа |",
      new_text: "скидка действует с шестого заказа, кроме акций |",
      rationale: "Другой вариант той же договорённости",
      remark: 5,
      diff: [
        {
          kind: "removed",
          old_start: 20,
          new_start: 20,
          lines: ["| **REQ-004** | Постоянный гость — тот, у кого уже было пять заказов; скидка действует с шестого заказа |"],
        },
        {
          kind: "added",
          old_start: 21,
          new_start: 20,
          lines: ["| **REQ-004** | Постоянный гость — тот, у кого уже было пять заказов; скидка действует с шестого заказа, кроме акций |"],
        },
      ],
      overlaps: [1],
      state: "fit",
    },
    {
      number: 4,
      path: "README.md",
      layer: "tech_docs",
      old_text: "Скидка 15%.",
      new_text: "Скидка 10%.",
      rationale: "В заявке скидка 10%",
      remark: 3,
      diff: [
        { kind: "removed", old_start: 1, new_start: 1, lines: ["Скидка 15%."] },
        { kind: "added", old_start: 2, new_start: 1, lines: ["Скидка 10%."] },
      ],
      overlaps: [],
      state: "stale",
      reason: "прежнего фрагмента нет в файле — файл изменился или модель ошиблась",
    },
  ],
  file_hashes: {},
  warnings: [],
};

/** What became of each edit in the browser mode, where nothing is written: accepted ones count as written. */
function demoOutcomes(proposal: EditProposal, accepted: number[], rejected: number[]): EditOutcome[] {
  return proposal.edits.map((edit): EditOutcome => {
    if (edit.state !== "fit") return { number: edit.number, outcome: "dropped", reason: edit.reason };
    if (accepted.includes(edit.number)) return { number: edit.number, outcome: "written" };
    return { number: edit.number, outcome: rejected.includes(edit.number) ? "rejected" : "undecided" };
  });
}

/** A thing made in the project as the browser backend keeps it: `made` is its time as a number, for the order. */
type MadeItem = Omit<FeedItem, "at"> & { made: number };

const hoursAgo = (hours: number) => Date.now() - hours * 60 * 60 * 1000;

function seededFeed(): MadeItem[] {
  return [
    { kind: "video", path: `${MEDIA_DIR}\\video-2026-12-07-103000.mp4`, made: hoursAgo(50), chat: null, deletable: true, size: 27_262_976 },
    { kind: "video", path: `${MEDIA_DIR}\\video-2026-12-08-153000.mp4`, made: hoursAgo(26), chat: null, deletable: true, size: 31_457_280 },
    { kind: "podcast", path: `${MEDIA_DIR}\\podcast-2026-12-09-081500.m4a`, made: hoursAgo(3), chat: null, deletable: true, size: 14_889_779 },
    { kind: "report", path: "docs/mismatches/2026-12-09-0930.md", made: hoursAgo(2), chat: null, deletable: true, size: 18_841 },
    { kind: "document", path: "docs/decision.md", made: hoursAgo(1), chat: "1", deletable: true, size: 4_301 },
  ];
}

/** The size a file made in the browser backend gets: something plausible for its kind. */
const MADE_SIZE: Record<FeedKind, number> = {
  infographic: 1_468_006,
  podcast: 15_728_640,
  video: 27_262_976,
  report: 12_288,
  summary: 6_144,
  document: 3_072,
};

/** The folder of a path, as the app writes it: the media folder as is, a project folder under the project. */
function folderOf(root: string, path: string): string {
  const parts = path.split(/[\\/]/);
  parts.pop();
  const folder = parts.join("\\");
  return /^[A-Za-z]:/.test(folder) ? folder : `${root}\\${folder}`;
}

/** A file name as the app picks it: the date and the minute, e.g. `2026-12-09-1041`. */
function stamp(date: Date): string {
  return `${date.getFullYear()}-${two(date.getMonth() + 1)}-${two(date.getDate())}-${two(date.getHours())}${two(date.getMinutes())}`;
}

export function installBrowserBackend(params: URLSearchParams) {
  let settings = loadSettings(params);
  const failing = params.get("sync") === "fail";
  const noNotebook = params.get("login") === "missing";
  const consents = new Map<string, ConsentState>();
  const editConsents = new Map<string, ConsentState>();
  const syncs = new Map<string, { startedAt: number; finishedAt: string | null }>();
  const chatsByRoot = new Map<string, StoredChat[]>([[ROOT, seededChats()]]);
  let nextChatId = 3;
  const feedByRoot = new Map<string, MadeItem[]>([[ROOT, seededFeed()]]);
  const generating = new Map<string, MediaGenerating>();
  const discussionSteps = new Map<string, DiscussionStep>();

  const feedOf = (root: unknown): MadeItem[] => {
    const key = String(root);
    if (!feedByRoot.has(key)) feedByRoot.set(key, []);
    return feedByRoot.get(key) as MadeItem[];
  };
  const made = (root: unknown, item: Omit<MadeItem, "made">) => {
    const list = feedOf(root).filter((one) => !(one.kind === item.kind && one.path === item.path));
    list.push({ ...item, made: Date.now() });
    feedByRoot.set(String(root), list);
  };
  /** The creations the person stopped, by project and kind, until they notice it. */
  const stops = new Set<string>();
  const stopKey = (root: unknown, kind: CreationKind) => `${String(root)}\u0000${kind}`;
  /** Starts a creation afresh: a stop asked while none ran does not stop the next one. */
  const begin = (root: unknown, kind: CreationKind) => stops.delete(stopKey(root, kind));
  /** The summaries and drafts running now, by project and kind, as the app tells a window opened since. */
  const running = new Set<string>();
  async function tracked<T>(root: unknown, kind: CreationKind, run: () => Promise<T>): Promise<T> {
    running.add(stopKey(root, kind));
    try {
      return await run();
    } finally {
      running.delete(stopKey(root, kind));
    }
  }
  /** The drafts finished for each project and chat, kept until written or forgotten. */
  const finishedDrafts = new Map<string, DocumentDraft>();
  const chatKey = (root: unknown, chat: unknown) => `${String(root)}\u0000${String(chat)}`;
  /** Waits `ms` a slice at a time and fails as the app does, with `told`, once the person stops `kind`. */
  async function waitUnlessStopped(root: unknown, kind: CreationKind, ms: number, told = CANCELLED_TEXT) {
    for (let waited = 0; waited < ms; waited += STOP_POLL_MS) {
      if (stops.delete(stopKey(root, kind))) throw { kind: "cancelled", message: told } satisfies CommandError;
      await pause(STOP_POLL_MS);
    }
  }

  /** Goes through the three stages, `MEDIA_STAGE_MS` each, as the app tells them; a stop while saving keeps it. */
  async function makeMedia(root: unknown, kind: MediaKind): Promise<InfographicImage | MediaFile> {
    begin(root, "media");
    try {
      for (const stage of MEDIA_STAGES) {
        generating.set(String(root), { kind, stage });
        await waitUnlessStopped(root, "media", MEDIA_STAGE_MS, stage === "saving" ? KEPT_READY[kind] : CANCELLED_TEXT);
      }
    } finally {
      generating.delete(String(root));
    }
    const moment = new Date();
    const path = `${MEDIA_DIR}\\${kind}-${stamp(moment)}${two(moment.getSeconds())}.${MEDIA_EXT[kind]}`;
    made(root, { kind, path, chat: null, deletable: true, size: MADE_SIZE[kind] });
    const file = { path, made_at: localRfc3339(moment) };
    return kind === "infographic" ? { ...file, data_url: TINY_PNG } : file;
  }

  const chatsOf = (root: unknown): StoredChat[] => {
    const key = String(root);
    if (!chatsByRoot.has(key)) chatsByRoot.set(key, []);
    return chatsByRoot.get(key) as StoredChat[];
  };
  const chatOf = (root: unknown, id: unknown): StoredChat => {
    const found = chatsOf(root).find((chat) => chat.id === id);
    if (!found) throw { kind: "internal", message: `Чат ${String(id)} не найден` };
    return found;
  };
  /** Keeps remarks in a chat; a remark brings an archived chat back among the active. */
  const keep = (root: unknown, id: unknown, ...added: Remark[]) => {
    const chat = chatOf(root, id);
    chat.remarks.push(...added);
    chat.archived = false;
  };
  const matches = (chat: StoredChat, text: string) =>
    text === "" ||
    [chatTitle(chat), ...chat.remarks.map((remark) => remark.text)].some((part) => part.toLowerCase().includes(text.toLowerCase()));

  const notebookConsent = (root: string) =>
    consents.get(root) ?? consentFrom(params.get("consent"), { allowed: true, answered: true, problem: null });
  const editModelConsent = (root: string) =>
    editConsents.get(root) ?? consentFrom(params.get("claude"), { allowed: false, answered: false, problem: null });

  const marked = new Map<string, number>();

  const waitsForLayers = params.get("layers") === "waiting";
  let layerFiles: FileMark[] = [
    { path: "docs/client/brief.md", layer: "client", by: "claude_code" },
    { path: "docs/decision.md", layer: "docs", by: "claude_code" },
    { path: "docs/tz.md", layer: "client", by: "person" },
    { path: "letters/2026/contract.pdf", layer: "client", by: "claude_code" },
    { path: "LICENSE.md", layer: "none", by: "claude_code" },
    { path: "src/main.rs", layer: "code", by: "claude_code" },
  ];
  if (waitsForLayers) {
    layerFiles = [
      { path: "notes/call.md", layer: null, by: null },
      { path: "notes/letter.md", layer: null, by: null },
      ...layerFiles,
    ];
  }
  const unmarkedFiles = () => layerFiles.filter((file) => file.layer === null).length;

  /** The marking starts on the first status asked once Claude Code may run, and takes as long as a sync. */
  function status(root: string): KnowledgeStatus {
    if (waitsForLayers && unmarkedFiles() > 0) {
      const layers = { state: "not_marked", reason: "Claude Code не ответил вовремя" } as const;
      return { ...syncStatus(root), layers, unmarked_files: unmarkedFiles() };
    }
    if (params.get("layers") !== "unmarked") return syncStatus(root);
    const allowed = settings.mode === "test" || editModelConsent(root);
    if (allowed !== true && !allowed.answered) return { ...syncStatus(root), layers: { state: "needs_consent" } };
    if (allowed !== true && !allowed.allowed) {
      return { ...syncStatus(root), layers: { state: "not_marked", reason: "Отправка в Claude Code не разрешена" } };
    }
    const startedAt = marked.get(root) ?? Date.now();
    marked.set(root, startedAt);
    if (Date.now() - startedAt < SYNC_MS) return { state: "marking", summary: null, error: null, finished_at: null };
    return { ...syncStatus(root), layers: { state: "marked", client: 4, docs: 12, code: 40 } };
  }

  function syncStatus(root: string): KnowledgeStatus {
    if (settings.mode === "normal" && !notebookConsent(root).allowed) {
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
      notebook: settings.mode === "test" ? { state: "not_supported" } : { state: "known", email: "demo@example.com" },
      claude_code: { state: "found", version: "2.1.3" },
    };
  }

  /** The file at `path` as it lies now, a save in the window told, with `cited` marked when it holds it. */
  function openFile(path: string, cited: string | null = null): DocumentView {
    const text = cutSecrets(documentText(path));
    const at = cited === null ? -1 : text.indexOf(cited);
    return {
      path,
      kind: path.startsWith("docs/client/") ? "client" : /^(src|crates)\//.test(path) ? "code" : "docs",
      page: null,
      before: at < 0 ? text : text.slice(0, at),
      marked: at < 0 ? null : cited,
      after: at < 0 ? "" : text.slice(at + cited!.length),
    };
  }

  /** Files edited in the window, by path; the rest read as the demo has them. */
  const editedDocuments = new Map<string, string>();
  const documentText = (path: string) =>
    editedDocuments.get(path) ?? DEMO_TEXTS[path] ?? `# ${path}\n\nДемонстрационный файл браузерного режима.\n`;

  function documentSource(path: string): DocumentSource {
    const text = documentText(path);
    return { path, text, sha256: demoHash(text) };
  }

  /** What is kept of each original edited in the window, as it came first. */
  const keptVersions = new Map<string, { name: string; at: string | null; text: string }[]>();

  function saveDocument(path: string, text: string, base: string): SaveOutcome {
    const before = documentText(path);
    const now = demoHash(before);
    if (now !== base) return { state: "changed", sha256: now };
    if (path.startsWith("docs/client/originals/") && text !== before) {
      const kept = keptVersions.get(path) ?? [{ name: "as-came", at: null, text: before }];
      keptVersions.set(path, [...kept, { name: `edit-${kept.length}`, at: localIso(new Date()), text }]);
    }
    editedDocuments.set(path, text);
    return { state: "saved", sha256: demoHash(text) };
  }

  function originalVersions(path: string): OriginalVersion[] {
    const kept = keptVersions.get(path) ?? [];
    const versions = kept.map(({ name, at, text }, number): OriginalVersion => {
      const lines = (kind: DiffBlock["kind"]) =>
        demoDiff(kept[0].text, text).reduce((count, block) => count + (block.kind === kind ? block.lines.length : 0), 0);
      const told = { saved_at: at, added: lines("added"), removed: lines("removed") };
      if (number === 0) return { name, kind: "as_came", ...told };
      return number === kept.length - 1 ? { name: "now", kind: "now", ...told } : { name, kind: "edit", number, ...told };
    });
    return versions.reverse();
  }

  function versionText(path: string, version: string): string {
    const kept = keptVersions.get(path)?.find(({ name }) => name === version);
    return kept?.text ?? documentText(path);
  }

  const commands: Record<string, (args: Record<string, unknown>) => unknown> = {
    default_project_root: () => ROOT,
    remember_project: () => null,
    open_test_project: () => TEST_ROOT,
    reset_test_project: () => TEST_ROOT,
    running_operation: () => null,
    get_settings: () => settings,
    save_settings: ({ settings: next }) => {
      settings = next as Settings;
      localStorage.setItem(SETTINGS_KEY, JSON.stringify(settings));
      return null;
    },
    get_consent: ({ root }) => notebookConsent(root as string),
    set_consent: ({ root, allowed, replaceDamaged }) => {
      const written = consentWritten(notebookConsent(root as string), allowed, replaceDamaged);
      consents.set(root as string, written);
      return written;
    },
    get_edit_model_consent: ({ root }) => editModelConsent(root as string),
    set_edit_model_consent: ({ root, allowed, replaceDamaged }) => {
      const written = consentWritten(editModelConsent(root as string), allowed, replaceDamaged);
      editConsents.set(root as string, written);
      return written;
    },
    open_project: ({ root }) => {
      const previous = syncs.get(root as string);
      syncs.set(root as string, { startedAt: Date.now(), finishedAt: previous?.finishedAt ?? null });
      return status(root as string);
    },
    knowledge_status: ({ root }) => status(root as string),
    project_layers: () => layerFiles,
    set_files_layer: ({ paths, layer }) => {
      const wanted = new Set(paths as string[]);
      const fitting = (path: string) => (layer === "code" && path.endsWith(".pdf") ? "docs" : (layer as FileLayer));
      layerFiles = layerFiles.map((file) => (wanted.has(file.path) ? { path: file.path, layer: fitting(file.path), by: "person" } : file));
      return layerFiles;
    },
    mark_layers_again: () => {
      layerFiles = layerFiles.map((file) => (file.layer === null ? { ...file, layer: "client", by: "claude_code" } : file));
      return null;
    },
    accounts,
    check_login: () =>
      settings.mode === "test"
        ? { state: "not_needed" }
        : noNotebook
          ? { state: "not_installed", reason: "программа notebooklm не найдена (notebooklm)" }
          : { state: "signed_in", email: "demo@example.com" },
    restore_login: () => (settings.mode === "test" ? { state: "not_needed" } : { state: "restored" }),
    log_in_notebook: () => (settings.mode === "test" ? { state: "not_needed" } : { state: "done" }),
    project_files: () => FILES,
    open_file: ({ path }) => openFile(path as string),
    file_problems: async ({ path, text }): Promise<FileProblems> => {
      await new Promise((resolve) => setTimeout(resolve, 400));
      return demoProblems(path as string, (text as string | null) ?? openFile(path as string).before);
    },
    readable_text: ({ text }) => cutSecrets(text as string),
    format_settings: () => ({ options: {}, file: null, unread: null }),
    document_source: ({ path }) => documentSource(path as string),
    document_changes: ({ path, text }) => demoDiff(documentText(path as string), text as string),
    save_document: ({ path, text, base }) => saveDocument(path as string, text as string, base as string),
    original_versions: ({ path }) => originalVersions(path as string),
    version_changes: ({ path, version }) =>
      demoDiff(cutSecrets(versionText(path as string, "as-came")), cutSecrets(versionText(path as string, version as string))),
    restore_version: ({ path, version, base }) =>
      saveDocument(path as string, versionText(path as string, version as string), base as string),
    open_citation: ({ package: pkg }) => openFile(String(pkg)),
    open_place: ({ place }) => openFile((place as Place).path, (place as Place).cited_text),
    chats: ({ root, text, archived }) =>
      chatsOf(root)
        .filter((chat) => chat.archived === archived && matches(chat, String(text)))
        .map(toEntry)
        .sort((a, b) => b.last_at.localeCompare(a.last_at)),
    create_chat: ({ root }) => {
      const chat: StoredChat = { id: String(nextChatId++), title: null, created_at: now(), archived: false, remarks: [] };
      chatsOf(root).push(chat);
      return toEntry(chat);
    },
    rename_chat: ({ root, chat, title }) => {
      chatOf(root, chat).title = String(title).trim() || null;
      return null;
    },
    archive_chat: ({ root, chat, archived }) => {
      chatOf(root, chat).archived = archived as boolean;
      return null;
    },
    delete_chat: ({ root, chat }) => {
      chatsByRoot.set(
        String(root),
        chatsOf(root).filter((stored) => stored.id !== chat),
      );
      return null;
    },
    start_chats_over: () => {
      throw { kind: "refused", message: "Запись чатов не повреждена: начинать заново нечего" };
    },
    changed_files: () => CHANGED_FILES,
    discussion: ({ root, chat }) => ({ remarks: demoRemarks(chatOf(root, chat).remarks) }),
    keep_decisions: ({ root, chat, decisions }) => {
      keep(root, chat, ...(decisions as Decision[]).map((decision): Remark => ({ kind: "decision", text: demoSentence(decision), citations: [], at: now(), decision })));
      return null;
    },
    ask_in_discussion: async ({ root, chat, question, attached }) => {
      await pause(800);
      const about = /скидк|оплат|доставк|расход/i.test(String(question));
      const mismatches = about ? demoComparison("", chatOf(root, chat).remarks).mismatches.map(({ mismatch, verdict }) => ({ mismatch, ...(verdict ? { verdict } : {}) })) : [];
      const answer: ChatAnswer = { ...demoAnswer(), mismatches, ...(failing ? { knowledge_may_be_stale: true } : {}) };
      keep(
        root,
        chat,
        { kind: "question", text: String(question), citations: [], at: now(), attached: attached as Attachment[] },
        { kind: "answer", text: answer.answer, citations: answer.citations, at: now(), sources: answer.sources, mismatches },
      );
      return answer;
    },
    summarize_project: async ({ root }) => {
      begin(root, "summary");
      await tracked(root, "summary", async () => {
        try {
          for (const step of ["asking", "saving"] as const) {
            discussionSteps.set(String(root), step);
            await waitUnlessStopped(root, "summary", SUMMARY_STEP_MS);
          }
        } finally {
          discussionSteps.delete(String(root));
        }
      });
      const answer: ChatAnswer = { answer: DEMO_SUMMARY, citations: [] };
      const path = `docs/summaries/${stamp(new Date())}.md`;
      made(root, { kind: "summary", path, chat: null, deletable: true, size: MADE_SIZE.summary });
      return { answer, warnings: [], path };
    },
    draft_document: async ({ root, chat, path }): Promise<DocumentDraft> => {
      begin(root, "draft");
      return tracked(root, "draft", async () => {
        await waitUnlessStopped(root, "draft", DRAFT_MS);
        const text = "# Решение\n\nДемонстрационный документ браузерного режима.\n";
        const draft: DocumentDraft = {
          path: String(path),
          text,
          base_hash: null,
          diff: [{ kind: "added", old_start: 1, new_start: 1, lines: text.trimEnd().split("\n") }],
          warnings: [],
        };
        finishedDrafts.set(chatKey(root, chat), draft);
        return draft;
      });
    },
    write_draft: ({ root, chat, draft }) => {
      finishedDrafts.delete(chatKey(root, chat));
      const path = (draft as DocumentDraft).path;
      keep(root, chat, { kind: "document", text: path, citations: [], at: now() });
      made(root, { kind: "document", path, chat: String(chat), deletable: true, size: MADE_SIZE.document });
      return null;
    },
    write_edits: ({ root, chat, proposal, accepted, rejected }): EditsWritten => {
      const edits = demoOutcomes(proposal as EditProposal, accepted as number[], rejected as number[]);
      const count = (outcome: string) => edits.filter((edit) => edit.outcome === outcome).length;
      const counts = {
        proposed: edits.length,
        written: count("written"),
        rejected: count("rejected"),
        dropped: count("dropped"),
      };
      const summary = `Итог правок: предложено ${counts.proposed}, записано ${counts.written}, отклонено ${counts.rejected}, отпало ${counts.dropped}. В демонстрации файлы не меняются.`;
      keep(root, chat, { kind: "edits", text: summary, citations: [], at: now() });
      return { edits, counts, summary, warnings: [] };
    },
    analysis_state: () => ({ state: "idle" }),
    analyze: async (): Promise<SavedReport> => {
      await pause(1200);
      const { path, report } = demoComparison("docs/mismatches/2026-12-09-0930.md");
      return { path, report };
    },
    draftable_documents: () => ["README.md", "docs/architecture.md"],
    discussion_step: ({ root }) => discussionSteps.get(String(root)) ?? null,
    propose_edits: async (): Promise<EditProposal> => {
      await pause(1200);
      return DEMO_PROPOSAL;
    },
    propose_task_edits: async ({ root, chat, task }): Promise<EditProposal> => {
      keep(root, chat, { kind: "task", text: String(task).trim(), citations: [], at: now() });
      await pause(1200);
      return DEMO_PROPOSAL;
    },
    cancel_edits: () => null,
    cancel_creation: ({ root, kind }) => {
      stops.add(stopKey(root, kind as CreationKind));
      return null;
    },
    creations_running: ({ root }): CreationKind[] =>
      (["summary", "draft"] as const).filter((kind) => running.has(stopKey(root, kind))),
    finished_draft: ({ root, chat }) => finishedDrafts.get(chatKey(root, chat)) ?? null,
    forget_draft: ({ root, chat }) => {
      finishedDrafts.delete(chatKey(root, chat));
      return null;
    },
    media_supported: () => true,
    hide_to_tray: () => null,
    tray_podcast_state: () => null,
    media_state: ({ root }) => ({ infographic: null, podcast: null, video: null, generating: generating.get(String(root)) ?? null }),
    media_generating: ({ root }) => generating.get(String(root)) ?? null,
    media_failure: () => null,
    summary_failure: () => null,
    draft_failure: () => null,
    chat_question: () => null,
    infographic: ({ root }) => makeMedia(root, "infographic"),
    podcast: ({ root }) => makeMedia(root, "podcast"),
    video: ({ root }) => makeMedia(root, "video"),
    project_feed: ({ root }): FeedItem[] =>
      [...feedOf(root)]
        .sort((a, b) => b.made - a.made)
        .map(({ made: moment, ...item }) => ({ ...item, at: localRfc3339(new Date(moment)) })),
    delete_feed_item: ({ root, kind, path }) => {
      const item = feedOf(root).find((one) => one.kind === kind && one.path === path);
      if (!item?.deletable) throw { kind: "refused", message: "Этот элемент ленты удалить нельзя" };
      feedByRoot.set(
        String(root),
        feedOf(root).filter((one) => one !== item),
      );
      if (kind === "summary") {
        for (const chat of chatsOf(root)) {
          for (const remark of chat.remarks) if (remark.file === path) remark.file_deleted = true;
        }
      }
      return null;
    },
    rename_feed_item: ({ root, kind, path, name }) => {
      const item = feedOf(root).find((one) => one.kind === kind && one.path === path);
      if (item === undefined) throw { kind: "refused", message: "Этого нет в ленте проекта" };
      const wanted = String(name).trim();
      if (wanted === "") throw { kind: "refused", message: "Введите название" };
      const symbol = [...wanted].find((one) => '/\\:*?"«»<>|'.includes(one));
      if (symbol !== undefined) throw { kind: "refused", message: `Название не может содержать ${symbol}` };
      if (wanted.endsWith(".")) throw { kind: "refused", message: "Название не может кончаться точкой" };
      const folder = folderOf(String(root), item.path);
      const extension = item.path.slice(item.path.lastIndexOf("."));
      const renamed = `${item.path.slice(0, Math.max(item.path.lastIndexOf("/"), item.path.lastIndexOf("\\")) + 1)}${wanted}${extension}`;
      const taken = feedOf(root).some(
        (one) => one !== item && folderOf(String(root), one.path) === folder && one.path.toLowerCase() === renamed.toLowerCase(),
      );
      if (taken) throw { kind: "refused", message: `В ${folder} уже есть «${wanted}» — выберите другое` };
      for (const chat of chatsOf(root)) {
        for (const remark of chat.remarks) {
          if (remark.file === item.path) remark.file = renamed;
          if (remark.kind === "document" && remark.text === item.path) remark.text = renamed;
        }
      }
      item.path = renamed;
      return renamed;
    },
    feed_folder: ({ root, kind, path }): FeedFolder => {
      if (!feedOf(root).some((one) => one.kind === kind && one.path === path)) {
        throw { kind: "refused", message: "Этого нет в ленте проекта" };
      }
      const folder = folderOf(String(root), String(path));
      const files = feedOf(root)
        .filter((one) => folderOf(String(root), one.path) === folder)
        .map((one) => ({ name: one.path.split(/[\\/]/).pop() ?? one.path, size: one.size }))
        .sort((a, b) => a.name.localeCompare(b.name));
      return { path: folder, files };
    },
    open_created: ({ path, kind }): DocumentView => ({
      path: String(path),
      kind: kind === "report" ? "report" : "docs",
      page: null,
      before: kind === "summary" ? DEMO_SUMMARY : `# ${String(path)}\n\nДемонстрационный файл браузерного режима.\n`,
      marked: null,
      after: "",
    }),
    compare_report: ({ root, path, chat }): ReportComparison =>
      demoComparison(String(path), chat === null ? [] : chatOf(root, chat).remarks),
    "plugin:dialog|open": () => OTHER_ROOT,
    show_window: () => null,
    "plugin:window|destroy": () => null,
  };

  mockWindows("main");
  mockIPC(
    (cmd, args) => {
      const handler = commands[cmd];
      if (!handler) throw { kind: "internal", message: `Браузерный режим: команда «${cmd}» не поддержана` };
      return handler((args ?? {}) as Record<string, unknown>);
    },
    { shouldMockEvents: true },
  );
}
