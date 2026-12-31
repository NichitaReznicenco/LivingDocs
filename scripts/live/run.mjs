// Checks the built program in its real window: each scenario starts it on a data folder of its own with stand-ins for
// `notebooklm` and `claude`, and drives it over the Chrome DevTools Protocol. Nothing leaves the machine.
//
//   npm run tauri build -- --no-bundle     build what is checked
//   npm run test:live                      every scenario, all at once
//   npm run test:live -- consent files     only these
//
// LIVINGDOCS_EXE names another program than target/release/livingdocs.exe.

import { execFileSync, spawn } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const SCENARIOS = ["consent", "files", "versions", "settings", "reset", "failures", "questions"];
const FIRST_PORT = 9341;

const here = dirname(fileURLToPath(import.meta.url));
const exe = resolve(process.env.LIVINGDOCS_EXE ?? join(here, "../../target/release/livingdocs.exe"));
const asked = process.argv.slice(2);
const unknown = asked.filter((name) => !SCENARIOS.includes(name));
if (unknown.length > 0) fail(`нет такого сценария: ${unknown.join(", ")}; есть ${SCENARIOS.join(", ")}`);
if (!existsSync(exe)) fail(`нет ${exe} — соберите программу: npm run tauri build -- --no-bundle`);

const out = mkdtempSync(join(tmpdir(), "livingdocs-live-"));
const standIns = join(out, "stand-in");
mkdirSync(standIns);
copyFileSync(join(here, "stand-in.mjs"), join(standIns, "stand-in.mjs"));
execFileSync("rustc", ["-O", join(here, "stand-in.rs"), "-o", join(standIns, "notebooklm.exe")], { stdio: "inherit" });
copyFileSync(join(standIns, "notebooklm.exe"), join(standIns, "claude.exe"));

const wanted = asked.length > 0 ? asked : SCENARIOS;
console.log(`программа: ${exe}\nснимки и данные: ${out}\n`);
const passed = await Promise.all(wanted.map((name, at) => run(name, FIRST_PORT + at)));
const failed = wanted.filter((_, at) => !passed[at]);
console.log(failed.length === 0 ? `все сценарии прошли: ${wanted.join(", ")}` : `не прошли: ${failed.join(", ")}`);
process.exit(failed.length === 0 ? 0 : 1);

/** Its words are told together once it ends, so scenarios running at once do not mix. */
function run(name, port) {
  const script = spawn(process.execPath, [join(here, `${name}.mjs`), exe, join(out, name), String(port), standIns], {
    stdio: ["ignore", "pipe", "pipe"],
  });
  let told = "";
  for (const pipe of [script.stdout, script.stderr]) pipe.setEncoding("utf8").on("data", (words) => (told += words));
  return new Promise((done) =>
    script.on("exit", (code) => {
      console.log(`=== ${name}\n${told}`);
      done(code === 0);
    }),
  );
}

function fail(reason) {
  console.error(reason);
  process.exit(2);
}
