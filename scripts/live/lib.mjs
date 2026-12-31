// What the scenarios share: the program started on its own data folder, its window looked at and acted in, and what the
// stand-ins were asked. A scenario is started by run.mjs with <program> <new folder> <debugging port> <stand-ins>.

import { execFileSync, spawn } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { delimiter, dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

export const [exe, out, port, standIns] = process.argv.slice(2);
export const data = join(out, "data");
export const testProject = join(data, "test-project");
const state = join(out, "state");
const FIXTURE = join(dirname(fileURLToPath(import.meta.url)), "../../crates/livingdocs-core/fixtures/test-project");
const PAGE_WITHIN_MS = 30_000;
/** What is there already is seen at once, so this is only how long a failure takes. */
const PATIENCE_MS = 15_000;
const LOOK_AGAIN_MS = 60;

export const env = {
  ...process.env,
  PATH: standIns + delimiter + process.env.PATH,
  STAND_IN_STATE: state,
  LIVINGDOCS_DATA_DIR: data,
};
export const wait = (ms) => new Promise((done) => setTimeout(done, ms));
export const read = (path) => readFileSync(path, "utf8").replaceAll("\r\n", "\n");

const results = [];

export function check(name, ok, seen) {
  results.push(Boolean(ok));
  console.log(ok ? "OK  " : "FAIL", name, seen === undefined ? "" : JSON.stringify(seen));
}

export async function scenario(act) {
  try {
    await act();
  } catch (error) {
    check("сценарий дошёл до конца", false, String(error.stack ?? error).slice(0, 600));
  }
  console.log(`итог: ${results.filter(Boolean).length} из ${results.length}`);
  process.exit(results.every(Boolean) ? 0 : 1);
}

/** The data folder as a person's settings leave it, with the stand-in for the notebook's CLI. */
export function prepare(settings) {
  if (existsSync(out)) throw new Error(`${out} exists already`);
  for (const dir of [data, state]) mkdirSync(dir, { recursive: true });
  standInsTake({});
  writeFileSync(
    join(data, "settings.json"),
    JSON.stringify({ notebooklm_path: join(standIns, "notebooklm.exe"), theme: "light", ...settings }),
  );
}

/** `cpSync` garbles the name of the folder it makes on Windows once that is not ASCII, in Node 22.24 at least. */
export function copyFolder(from, to) {
  mkdirSync(to, { recursive: true });
  for (const entry of readdirSync(from, { withFileTypes: true })) {
    const [source, target] = [join(from, entry.name), join(to, entry.name)];
    if (entry.isDirectory()) copyFolder(source, target);
    else copyFileSync(source, target);
  }
}

/** The coffee shop of the test project as a person's own one, in a git repository. */
export function ownProject(name) {
  const root = join(out, name);
  copyFolder(FIXTURE, root);
  const git = (...args) =>
    execFileSync("git", ["-C", root, "-c", "user.name=check", "-c", "user.email=check@example.com", ...args], { stdio: "ignore" });
  git("init");
  git("add", "-A");
  git("commit", "-m", "Start");
  return root;
}

/**
 * How long in ms the stand-ins take over a source (`add`), a question (`ask`), media (`media`) and the check of the
 * login (`login`), which holds a window that loads; `refuse` has the notebook refuse the question once its time is over,
 * `expired` turns the login away, read as each answer is given, until `login` is run.
 */
export function standInsTake({ add = 0, ask = 0, media = 0, login = 0, refuse = false, expired = false }) {
  writeFileSync(join(state, "speed.json"), JSON.stringify({ add, ask, media, login, refuse, expired }));
}

/** What the stand-ins were asked, from the first call or from the last `mark` on. */
export const calls = {
  from: 0,
  all() {
    const file = join(state, "calls.jsonl");
    if (!existsSync(file)) return [];
    return readFileSync(file, "utf8").split("\n").filter(Boolean).map((line) => JSON.parse(line));
  },
  mark() {
    this.from = this.all().length;
  },
  since(event) {
    return this.all().slice(this.from).filter((call) => call.event === event);
  },
  /** The titles of the sources the stand-in notebook holds now. */
  sources() {
    const file = join(state, "sources.json");
    return existsSync(file) ? JSON.parse(readFileSync(file, "utf8")).map(({ title }) => title) : [];
  },
  /** The titles it holds twice: an older version of a package left beside the new one. */
  twice() {
    return this.sources().filter((title, at, all) => all.indexOf(title) !== at);
  },
};

export async function happens(what, ms = 30_000) {
  const end = Date.now() + ms;
  while (Date.now() < end) {
    if (what()) return true;
    await wait(25);
  }
  return false;
}

export function alive(pid) {
  try {
    process.kill(pid, 0);
    return true;
  } catch {
    return false;
  }
}

/** Runs in the page before every look: the code editor lives in a shadow root, which the document does not search. */
const PRELUDE = `
  const $$ = (css) => {
    const editor = document.querySelector(".modal--file .code-editor-host")?.shadowRoot;
    return [...document.querySelectorAll(css), ...(editor?.querySelectorAll(css.replaceAll(".modal--file ", "")) ?? [])];
  };
  const $1 = (css) => $$(css)[0] ?? null;
`;

const CLICKABLE = 'button, [role="tab"], [role="radio"], [role="menuitem"]';

/**
 * Starts the program from the folder `cwd` and gives the ways to look at its window and to act in it. A look waits for
 * what it looks for, `PATIENCE_MS` at most unless told otherwise.
 */
export async function start({ cwd = out } = {}) {
  const app = spawn(exe, [], {
    cwd,
    env: { ...env, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}` },
    stdio: "ignore",
  });
  const self = { gone: false };
  app.on("exit", () => (self.gone = true));
  const page = await pageOf(self);
  const socket = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise((resolve, reject) => ((socket.onopen = resolve), (socket.onerror = reject)));
  let id = 0;
  const waiting = new Map();
  socket.onmessage = ({ data: words }) => {
    const answer = JSON.parse(words);
    waiting.get(answer.id)?.(answer);
  };
  socket.onclose = () => {
    for (const answer of waiting.values()) answer({});
  };

  self.send = (method, params = {}) =>
    socket.readyState === WebSocket.OPEN
      ? new Promise((done) => (waiting.set(++id, done), socket.send(JSON.stringify({ id, method, params }))))
      : Promise.resolve({});
  self.run = async (body) => {
    const expression = `(async () => { ${PRELUDE} ${body} })()`;
    const { result } = await self.send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
    const thrown = result?.exceptionDetails;
    if (thrown) throw new Error(thrown.exception?.description ?? JSON.stringify(thrown));
    return result?.result?.value;
  };
  /** Looks again until `body` returns something, and gives back what it returned last. */
  self.until = async (body, ms = PATIENCE_MS) => {
    const end = Date.now() + ms;
    for (;;) {
      const value = await self.run(body).catch(() => undefined);
      if (value || Date.now() > end || self.gone) return value;
      await wait(LOOK_AGAIN_MS);
    }
  };
  /** Clicks what is called `words`; the last match is on top: a question over a window over the panel. */
  self.click = (words, { role = CLICKABLE, ms = PATIENCE_MS } = {}) =>
    self.until(
      `const named = (e) => e.innerText.trim() === ${JSON.stringify(words)} || e.getAttribute("aria-label") === ${JSON.stringify(words)};
       const e = [...document.querySelectorAll(${JSON.stringify(role)})].filter((e) => e.offsetParent && !e.disabled && named(e)).at(-1);
       e?.click();
       return e !== undefined;`,
      ms,
    );
  self.sees = (words, ms) =>
    self.until(
      `return document.body.innerText.includes(${JSON.stringify(words)})
         || [...document.querySelectorAll("[aria-label]")].some((e) => e.getAttribute("aria-label").includes(${JSON.stringify(words)}));`,
      ms,
    );
  /** Types `words` into the field found by `css`, as React hears it. */
  self.fill = (css, words, ms) =>
    self.until(
      `const field = document.querySelector(${JSON.stringify(css)});
       if (!field || field.disabled) return false;
       Object.getOwnPropertyDescriptor(Object.getPrototypeOf(field), "value").set.call(field, ${JSON.stringify(words)});
       field.dispatchEvent(new Event("input", { bubbles: true }));
       return true;`,
      ms,
    );
  /** Loads the page anew, as F5 does, and tells whether it came. */
  self.reload = async () => {
    /* `Page.reload` may answer before the old page is gone, where what is waited for after it may stand already. */
    await self.run(`window.beforeReload = true;`);
    await self.send("Page.reload");
    return self.until(`return window.beforeReload === undefined;`, 20_000);
  };
  self.shot = async (name) => {
    const { result } = await self.send("Page.captureScreenshot", { format: "png" });
    if (result) writeFileSync(join(out, `${name}.png`), Buffer.from(result.data, "base64"));
  };
  self.openSettings = async (tab) => {
    await self.click("Профиль и настройки", { role: "button" });
    return self.click(tab, { role: '[role="tab"]' });
  };
  self.openFile = async (path) => {
    await self.click("Файлы");
    await self.until(
      `const e = document.querySelector('[role="treeitem"][data-path=${JSON.stringify(path)}] button'); e?.click(); return e !== null;`,
      15_000,
    );
    return self.until(`return $1(".modal--file .cm-content") !== null || $1(".modal--file .modal-text--laid-out") !== null;`);
  };
  self.editor = () => self.run(`return $$(".modal--file .cm-line").map((line) => line.textContent).join("\\n");`);
  /**
   * Selects `from`, which stands within `inside`, with the mouse and types `to` over it. A selection made in the page's
   * script reaches the editor by an event of its own, maybe after the text typed next.
   */
  self.typeOver = async (from, to, inside = from) => {
    const spot = await self.until(`
      const line = $$(".modal--file .cm-line").find((line) => line.textContent.includes(${JSON.stringify(inside)}));
      if (!line) return null;
      line.scrollIntoView({ block: "nearest" });
      const start = line.textContent.indexOf(${JSON.stringify(inside)}) + ${JSON.stringify(inside)}.indexOf(${JSON.stringify(from)});
      const at = (offset) => {
        const walk = document.createTreeWalker(line, NodeFilter.SHOW_TEXT);
        for (let node; (node = walk.nextNode()); offset -= node.length) if (offset <= node.length) return [node, offset];
      };
      const range = document.createRange();
      range.setStart(...at(start));
      range.setEnd(...at(start + ${from.length}));
      const { left, right, top, bottom } = range.getBoundingClientRect();
      return { left, right, y: (top + bottom) / 2, line: line.textContent };`);
    if (!spot) throw new Error(`в редакторе нет строки «${inside}»`);
    const mouse = (type, x) => self.send("Input.dispatchMouseEvent", { type, x, y: spot.y, button: "left", buttons: 1, clickCount: 1 });
    await mouse("mousePressed", spot.left + 0.5);
    await mouse("mouseMoved", spot.right - 0.5);
    await mouse("mouseReleased", spot.right - 0.5);
    if (to === "") await self.key("Backspace", 8);
    else await self.send("Input.insertText", { text: to });
    const typed = spot.line.replace(inside, inside.replace(from, to));
    const there = await self.until(`return $$(".modal--file .cm-line").some((line) => line.textContent === ${JSON.stringify(typed)});`);
    if (!there) throw new Error(`«${to}» не встало на место «${from}»`);
  };
  self.key = async (key, code, modifiers = 0) => {
    const name = key.length === 1 ? `Key${key.toUpperCase()}` : key;
    for (const type of ["rawKeyDown", "keyUp"]) {
      await self.send("Input.dispatchKeyEvent", { type, key, code: name, windowsVirtualKeyCode: code, modifiers });
    }
  };
  /** The window's own cross: without /F taskkill sends WM_CLOSE, as the cross does. */
  self.cross = () => execFileSync("taskkill", ["/PID", String(app.pid)], { stdio: "ignore" });
  self.stop = async () => {
    if (!self.gone) {
      try {
        self.cross();
      } catch {}
    }
    if (!(await happens(() => self.gone, 4_000))) app.kill();
    await happens(() => self.gone, 4_000);
    socket.close();
  };
  await self.send("Page.enable");
  return self;
}

async function pageOf(app) {
  const end = Date.now() + PAGE_WITHIN_MS;
  while (Date.now() < end && !app.gone) {
    try {
      const pages = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
      const page = pages.find(({ type, url }) => type === "page" && url.includes("tauri"));
      if (page) return page;
    } catch {}
    await wait(200);
  }
  throw new Error(app.gone ? "программа закрылась при запуске" : "окно не открылось");
}
