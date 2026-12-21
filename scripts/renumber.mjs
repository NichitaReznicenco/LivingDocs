// Ticket and ADR numbers are assigned right before a PR: files created on a branch as
// NNN-<slug>.md (NNNN for ADRs) get the next free numbers after rebasing on main, and every
// reference to them in docs/ is rewritten, the local JSON of journals included. `--check` only reports duplicates and leftovers.
//
//   npm run renumber                          assign numbers and rewrite references
//   node scripts/renumber.mjs --check         fail on duplicates or placeholders
//   node scripts/renumber.mjs --check --allow-placeholders   draft PRs

import { execFileSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync, renameSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

export const FOLDERS = [
  { dir: "docs/issues", width: 3 },
  { dir: "docs/adr", width: 4 },
];

const DOCS_ROOT = "docs";

const placeholderOf = (width) => "N".repeat(width);

/** Numbered or placeholder file of a folder; anything else (README.md, notes) is ignored. */
function parse(name, width) {
  const pattern = new RegExp(`^(\\d{${width}}|${placeholderOf(width)})-([a-z0-9][a-z0-9-]*)\\.md$`);
  const match = pattern.exec(name);
  if (!match) return null;
  const [, prefix, slug] = match;
  return prefix === placeholderOf(width) ? { placeholder: true, slug } : { number: Number(prefix), slug };
}

const pad = (number, width) => String(number).padStart(width, "0");

/** Placeholders, in the order given, get the numbers right after the highest existing one. */
export function planRenumber({ names, width }) {
  const parsed = names.map((name) => ({ name, file: parse(name, width) })).filter(({ file }) => file);
  const highest = Math.max(0, ...parsed.filter(({ file }) => !file.placeholder).map(({ file }) => file.number));
  const renames = new Map();
  let next = highest + 1;
  for (const { name, file } of parsed) {
    if (!file.placeholder) continue;
    renames.set(name, `${pad(next, width)}-${file.slug}.md`);
    next += 1;
  }
  return renames;
}

const compareCreated = (a, b) => (a === b ? 0 : a < b ? -1 : 1);

/**
 * Oldest first, then by name, but never before the placeholders named in `Blocked by`:
 * tickets sliced together share one commit time. A cycle falls back to the plain order.
 */
export function creationOrder(placeholders) {
  const byAge = [...placeholders].sort((a, b) => compareCreated(a.created, b.created) || a.name.localeCompare(b.name));
  const pending = new Set(byAge.map(({ name }) => name));
  const order = [];
  while (pending.size > 0) {
    const waiting = byAge.filter(({ name }) => pending.has(name));
    const next = waiting.find(({ blockedBy }) => blockedBy.every((blocker) => !pending.has(blocker))) ?? waiting[0];
    order.push(next.name);
    pending.delete(next.name);
  }
  return order;
}

/** The line as a ticket's head writes it, plain or bold, alone or as an item of a list (`- **Blocked by:** …`). */
const BLOCKED_BY_LINE = /^(?:[-*+][ \t]+)?\**Blocked by:\**(.*)$/m;

/** Placeholders named in a ticket's `Blocked by:` line; numbered tickets there need no waiting. */
export function blockersIn(text, width) {
  const line = BLOCKED_BY_LINE.exec(text)?.[1] ?? "";
  const placeholderName = new RegExp(`(?<![\\w-])${placeholderOf(width)}-[a-z0-9][a-z0-9-]*\\.md`, "g");
  return line.match(placeholderName) ?? [];
}

/** The ticket's own `# NNN:` heading carries its number as well. */
export function numberHeading(text, width, number) {
  return text.replace(new RegExp(`^# ${placeholderOf(width)}(?=:)`, "m"), `# ${pad(number, width)}`);
}

const escapeRegExp = (text) => text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

/** Rewrites whole file names only: a longer name that merely starts the same way stays. */
export function rewriteReferences(text, renames) {
  let result = text;
  for (const [from, to] of renames) {
    result = result.replace(new RegExp(`(?<![\\w-])${escapeRegExp(from)}(?![\\w-])`, "g"), to);
  }
  return result;
}

export function findProblems({ dir, names, width, allowPlaceholders = false }) {
  const byNumber = new Map();
  const placeholders = [];
  for (const name of names) {
    const file = parse(name, width);
    if (!file) continue;
    if (file.placeholder) {
      placeholders.push(name);
      continue;
    }
    byNumber.set(file.number, [...(byNumber.get(file.number) ?? []), name]);
  }
  const problems = [];
  for (const [number, files] of byNumber) {
    if (files.length > 1) {
      problems.push(`${dir}: номер ${pad(number, width)} у нескольких файлов: ${files.join(", ")}`);
    }
  }
  if (!allowPlaceholders) {
    for (const name of placeholders) {
      problems.push(`${dir}: ${name} без номера — запусти npm run renumber`);
    }
  }
  return problems;
}

function filesIn(dir) {
  if (!existsSync(dir)) return [];
  return readdirSync(dir, { withFileTypes: true })
    .filter((entry) => entry.isFile())
    .map((entry) => entry.name)
    .sort();
}

const JOURNAL_ROOT = "docs/journal/";

/**
 * Files whose references to renamed tickets and ADRs are rewritten: every Markdown file under docs, and the JSON a
 * journal is rendered from (`<slug>.json`, `.facts.json`), kept only on its author's disk, since the next render
 * rebuilds the journal's `.md` from it.
 */
export function isReferenceFile(path) {
  const normalized = path.replaceAll("\\", "/");
  return normalized.endsWith(".md") || (normalized.startsWith(JOURNAL_ROOT) && normalized.endsWith(".json"));
}

function referenceFilesUnder(dir) {
  if (!existsSync(dir)) return [];
  return readdirSync(dir, { withFileTypes: true, recursive: true })
    .filter((entry) => entry.isFile())
    .map((entry) => join(entry.parentPath ?? entry.path, entry.name))
    .filter(isReferenceFile);
}

/** When git first saw the file; files git does not know yet come last. */
function addedAt(path) {
  try {
    const log = execFileSync("git", ["log", "--diff-filter=A", "--format=%at", "--reverse", "--", path], {
      encoding: "utf8",
      stdio: ["ignore", "pipe", "ignore"],
    });
    const first = log.split("\n").find(Boolean);
    return first ? Number(first) : Number.POSITIVE_INFINITY;
  } catch {
    return Number.POSITIVE_INFINITY;
  }
}

/** Numbered files first, then placeholders in creation order, blockers before the tickets they block. */
function inCreationOrder(dir, names, width) {
  const placeholders = names.filter((name) => parse(name, width)?.placeholder);
  const others = names.filter((name) => !placeholders.includes(name));
  const ordered = creationOrder(
    placeholders.map((name) => {
      const path = join(dir, name);
      return { name, created: addedAt(path), blockedBy: blockersIn(readFileSync(path, "utf8"), width) };
    }),
  );
  return [...others, ...ordered];
}

function check(allowPlaceholders) {
  const problems = FOLDERS.flatMap((folder) => findProblems({ ...folder, names: filesIn(folder.dir), allowPlaceholders }));
  for (const problem of problems) console.error(problem);
  if (problems.length === 0) console.log("Номера тикетов и ADR в порядке");
  return problems.length === 0 ? 0 : 1;
}

function renumber() {
  const renames = new Map();
  for (const folder of FOLDERS) {
    const planned = planRenumber({ ...folder, names: inCreationOrder(folder.dir, filesIn(folder.dir), folder.width) });
    for (const [from, to] of planned) {
      const target = join(folder.dir, to);
      renameSync(join(folder.dir, from), target);
      writeFileSync(target, numberHeading(readFileSync(target, "utf8"), folder.width, parse(to, folder.width).number));
      renames.set(from, to);
      console.log(`${folder.dir}: ${from} → ${to}`);
    }
  }
  if (renames.size === 0) {
    console.log("Заглушек NNN нет — перенумеровывать нечего");
  }
  for (const path of referenceFilesUnder(DOCS_ROOT)) {
    const text = readFileSync(path, "utf8");
    const rewritten = rewriteReferences(text, renames);
    if (rewritten !== text) writeFileSync(path, rewritten);
  }
  return check(false);
}

function main(args) {
  if (args.includes("--check")) return check(args.includes("--allow-placeholders"));
  return renumber();
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  process.exitCode = main(process.argv.slice(2));
}
