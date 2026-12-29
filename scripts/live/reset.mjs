import { spawn } from "node:child_process";
import { readdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { check, data, prepare, read, scenario, start, testProject, wait } from "./lib.mjs";

const TIMES = 10;
/** The window's own reading after each sync, and how many ms into it the reset is asked for. */
const READINGS = [["changed_files", 30], ["project_files", 5], ["project_layers", 5]];

/** The test project is reset while its files are read: by the window for a moment, by another program for longer. */
await scenario(async () => {
  prepare({ mode: "test" });
  const app = await start();
  const reset = () =>
    app.run(`return window.__TAURI_INTERNALS__.invoke("reset_test_project").then(() => null, (e) => e.message ?? String(e));`);
  try {
    await app.sees("Знания актуальны", 30_000);
    await wait(1_500);
    for (const [reading, after] of READINGS) {
      const refusals = [];
      for (let i = 0; i < TIMES; i++) {
        const refusal = await app.run(`
          const invoke = window.__TAURI_INTERNALS__.invoke;
          const other = invoke("${reading}", { root: ${JSON.stringify(testProject)} }).catch(() => {});
          await new Promise((done) => setTimeout(done, ${after}));
          const refusal = await invoke("reset_test_project").then(() => null, (e) => e.message ?? String(e));
          await other;
          return refusal;`);
        if (refusal) refusals.push(refusal);
        await wait(100);
      }
      check(`сброс во время ${reading} проходит`, refusals.length === 0, { отказов: refusals.length, из: TIMES, первый: refusals[0] });
    }

    const changed = join(testProject, "README.md");
    writeFileSync(changed, "правка до сброса\n");
    /* Node opens a file for others to delete, which lets Windows rename its folder; a folder worked in does not. */
    const holder = spawn(process.execPath, ["-e", "setInterval(() => {}, 1000)"], { cwd: join(testProject, "src"), stdio: "ignore" });
    await wait(500);
    const refusal = await reset();
    check(
      "папку держит другая программа — понятный отказ, проект цел",
      refusal?.includes("открыты в другой программе") && read(changed) === "правка до сброса\n",
      { отказ: refusal },
    );
    holder.kill();
    await wait(500);
    check("папку отпустили — сброс проходит", (await reset()) === null && read(changed) !== "правка до сброса\n");
    const beside = readdirSync(data).filter((name) => name.startsWith("test-project"));
    check("папок от сброса рядом нет", beside.length === 1, beside);
  } finally {
    await app.stop();
  }
});
