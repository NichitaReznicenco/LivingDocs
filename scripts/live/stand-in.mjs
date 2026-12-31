// Answers for `claude` and `notebooklm` in a live check and writes down what they were asked: calls.jsonl in the folder
// named by STAND_IN_STATE. How long an answer takes is read there from speed.json, so a scenario slows down only what
// it watches. Media always fail once they were awaited; a question is refused when speed.json says so. While it says
// `expired`, the login is turned away, until `login`.

import { randomUUID } from "node:crypto";
import { appendFileSync, existsSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const EDITS_TAKE_MS = 20_000;

const [name, ...args] = process.argv.slice(2);
const dir = process.env.STAND_IN_STATE;
const told = () => JSON.parse(readFileSync(join(dir, "speed.json"), "utf8"));
const speed = told();
const log = (event) => appendFileSync(join(dir, "calls.jsonl"), JSON.stringify({ at: Date.now(), name, ...event }) + "\n");
const say = (value) => process.stdout.write(JSON.stringify(value));
const wait = (ms) => new Promise((done) => setTimeout(done, ms));

await (name === "claude" ? claude() : notebooklm());

async function claude() {
  if (args.includes("--version")) {
    process.stdout.write("9.9.9 (stand-in)\n");
    return;
  }
  readInput();
  const schema = args[args.indexOf("--json-schema") + 1] ?? "";
  if (!schema.includes('"edits"')) {
    say({ is_error: true, subtype: "success", result: "stand-in marks nothing" });
    return;
  }
  log({ event: "edits-start", pid: process.pid });
  await wait(EDITS_TAKE_MS);
  log({ event: "edits-end" });
  say({ is_error: false, subtype: "success", result: "", structured_output: { edits: [] } });
}

async function notebooklm() {
  const kept = join(dir, "sources.json");
  const sources = () => (existsSync(kept) ? JSON.parse(readFileSync(kept, "utf8")) : []);
  const keep = (next) => writeFileSync(kept, JSON.stringify(next));
  const verb = args.filter((arg) => !arg.startsWith("-")).slice(0, 2).join(" ");
  /* Read as the answer is given: the login may run out while a question waits. */
  const turnedAway = () => {
    if (!told().expired) return false;
    say({ error: true, code: "AUTH_ERROR", message: "Authentication expired or invalid" });
    process.exitCode = 1;
    return true;
  };
  if (args[0] === "login") {
    writeFileSync(join(dir, "speed.json"), JSON.stringify({ ...told(), expired: false }));
    log({ event: "login" });
    process.stdout.write("Logged in\n");
  } else if (verb.startsWith("auth check")) {
    const checks = { storage_exists: true, json_valid: true, cookies_present: true, sid_cookie: true };
    const account = { email: "owner@example.com", authuser: 0 };
    await wait(speed.login);
    log({ event: "auth-end" });
    if (turnedAway()) return;
    say({ status: "ok", account, profile: null, checks: { ...checks, token_fetch: args.includes("--test") ? true : null } });
  } else if (verb.startsWith("auth refresh")) {
    if (turnedAway()) return;
    say({ status: "ok", verified: true });
  } else if (args[0] === "create") {
    log({ event: "create" });
    say({ notebook: { id: "stand-in-notebook", title: args[1], role: "owner" } });
  } else if (verb.startsWith("source add")) {
    readInput();
    const title = args[args.indexOf("--title") + 1];
    log({ event: "add-start", title });
    await wait(speed.add);
    const source = { id: randomUUID(), title, type: "pasted_text", url: null, status: "ready", status_id: 2 };
    keep([...sources(), source]);
    log({ event: "add-end", title });
    say({ source });
  } else if (verb.startsWith("source wait")) {
    say({ source_id: args[2], title: "", status: "ready", status_code: 2 });
  } else if (verb.startsWith("source list")) {
    say({ notebook_id: "stand-in-notebook", notebook_title: "stand-in", sources: sources() });
  } else if (verb.startsWith("source delete")) {
    log({ event: "delete", title: sources().find(({ id }) => id === args[2])?.title });
    keep(sources().filter(({ id }) => id !== args[2]));
    say({ action: "delete", source_id: args[2], success: true, status: "deleted" });
  } else if (args[0] === "ask") {
    readInput();
    log({ event: "ask-start", pid: process.pid });
    await wait(speed.ask);
    log({ event: "ask-end" });
    if (turnedAway()) return;
    if (speed.refuse) {
      say({ error: true, code: "NOTEBOOKLM_ERROR", message: "Отказ подставного блокнота" });
      process.exitCode = 1;
    } else say({ answer: "Ответ подставного блокнота.", conversation_id: "c", references: [] });
  } else if (args[0] === "generate") {
    log({ event: "media-start", kind: args[1] });
    say({ task_id: randomUUID(), status: "in_progress" });
  } else if (verb.startsWith("artifact wait")) {
    await wait(speed.media);
    log({ event: "media-end" });
    say({ artifact_id: args[2], status: "failed", url: null, error: "Generation failed on the server" });
    process.exitCode = 1;
  } else {
    log({ event: "unexpected", args });
    process.exitCode = 1;
  }
}

/** Reads the input to its end, or the program writing it would wait. */
function readInput() {
  try {
    readFileSync(0);
  } catch {}
}
