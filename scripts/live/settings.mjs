import { readFileSync, renameSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { check, copyFolder, data, out, prepare, read, scenario, start, testProject, wait } from "./lib.mjs";

/**
 * The folder, the theme and the layer of a whole folder in the settings, and the folder the next start opens. The system's folder dialog is not
 * driven: its answer is put in its place, everything after it is the program's own.
 */
await scenario(async () => {
  prepare({ mode: "test" });
  const own = join(out, "Своя кофейня");
  const other = join(out, "Другой проект");
  let app = await start();
  const picks = (path) =>
    app.run(`
      window.__real ??= window.fetch;
      window.fetch = async (...args) => {
        const url = decodeURIComponent(String(args[0]?.url ?? args[0]));
        if (!url.includes("plugin:dialog|open")) return window.__real(...args);
        return new Response(JSON.stringify(${JSON.stringify(path)}), { headers: { "Content-Type": "application/json", "Tauri-Response": "ok" } });
      };`);
  const card = (ending, ms) =>
    app.until(
      `const e = document.querySelector(".folder-card");
       const shown = e && { имя: e.querySelector(".settings-project-name").innerText, режим: e.querySelector(".folder-card-mode").innerText, путь: e.querySelector(".settings-path")?.innerText ?? "" };
       return shown && shown.путь.endsWith(${JSON.stringify(ending)}) && shown;`,
      ms,
    );
  /** A folder never asked about asks for the consent; a sync that ends well tells that the folder is really open. */
  const allow = async () => {
    await app.click("Разрешить", { ms: 20_000 });
    const synced = await app.sees("Знания актуальны", 30_000);
    await app.click("Закрыть", { ms: 1_500 });
    return synced;
  };
  const restart = async () => {
    await app.stop();
    app = await start();
  };
  try {
    await app.sees("Знания актуальны", 30_000);
    for (const to of [own, other]) copyFolder(testProject, to);

    const discount = join(testProject, "src/discount.ts");
    const asBuilt = read(discount);
    writeFileSync(discount, asBuilt.replace("0.15", "0.99"));
    await app.openSettings("Папка");
    await app.click("Сбросить тестовый проект");
    await app.click("Сбросить", { role: '[role="alertdialog"] button' });
    await wait(300);
    await app.until(`return document.querySelector('[role="alertdialog"]') === null;`, 15_000);
    await app.sees("Знания актуальны", 15_000);
    check("сброс возвращает тестовый проект", read(discount) === asBuilt && (await card(""))?.режим === "тестовый режим");

    const colour = () =>
      app.run(`return { тема: document.documentElement.dataset.theme, фон: getComputedStyle(document.querySelector('[role="dialog"]') ?? document.body).backgroundColor };`);
    await app.click("Профиль", { role: '[role="tab"]' });
    const light = await colour();
    await app.click("Тёмная", { role: '[role="radio"]' });
    await app.until(`return document.documentElement.dataset.theme === "dark";`, 2_000);
    await wait(700);
    const dark = await colour();
    await app.shot("dark");
    const kept = JSON.parse(readFileSync(join(data, "settings.json"), "utf8")).theme;
    await app.click("Закрыть");
    await restart();
    const again = await app.until(`return document.documentElement.dataset.theme === "dark" && document.querySelector("main") !== null;`, 15_000);
    check("тема меняется сразу и остаётся после перезапуска", light.тема === "light" && dark.тема === "dark" && light.фон !== dark.фон && kept === "dark" && again, { было: light, стало: dark });

    await app.sees("Знания актуальны", 30_000);
    await picks(own);
    await app.openSettings("Папка");
    await app.click("Открыть свою папку…");
    const ownSynced = await allow();
    await app.openSettings("Папка");
    const mine = await card("Своя кофейня");
    check("из тестового режима открыта своя папка, уже в обычном", ownSynced && mine?.режим === "обычный режим", mine);

    await app.click("Слои", { role: '[role="tab"]' });
    const layerOf = (folder, ms) =>
      app.until(
        `const row = [...document.querySelectorAll(".layer-folder")].find((e) => e.querySelector(".layer-folder-path").textContent === ${JSON.stringify(folder)});
         return row && { слой: row.querySelector("select").value, файлов: row.querySelector(".layer-folder-count").innerText };`,
        ms,
      );
    const asCame = await layerOf("docs/client");
    await app.run(`
      const row = [...document.querySelectorAll(".layer-folder")].find((e) => e.querySelector(".layer-folder-path").textContent === "docs/client");
      const choice = row.querySelector("select");
      Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, "value").set.call(choice, "docs");
      choice.dispatchEvent(new Event("change", { bubbles: true }));`);
    const marks = join(own, ".livingdocs.json");
    await app.until(`return [...document.querySelectorAll(".layer-folder select")].some((e) => e.value === "docs" && e.getAttribute("aria-label") === "Слой папки docs/client");`);
    const asSet = await layerOf("docs/client");
    const byHand = JSON.parse(read(marks)).layers?.person ?? {};
    check(
      "слой папки меняется сразу у всех её файлов и записан в проект",
      asCame?.слой === "client" && asSet?.слой === "docs" && Object.keys(byHand).join() === "docs" && byHand.docs.length === parseInt(asSet.файлов) && byHand.docs.every((path) => path.startsWith("docs/client/")),
      { было: asCame, стало: asSet, записано: byHand },
    );
    await app.shot("layers");
    await app.click("Папка", { role: '[role="tab"]' });

    await picks(other);
    await app.click("Открыть другую папку…");
    const otherSynced = await allow();
    await app.openSettings("Папка");
    const next = await card("Другой проект");
    check("в обычном режиме открыта другая папка", otherSynced && next?.режим === "обычный режим", next);
    await app.click("Закрыть");

    await restart();
    const reopened = await app.sees("Знания актуальны", 30_000);
    await app.openSettings("Папка");
    const last = await card("Другой проект", 15_000);
    check("после перезапуска открыта последняя папка", reopened && last?.режим === "обычный режим", last);
    await app.shot("last-folder");

    await app.click("Режим", { role: '[role="tab"]' });
    await app.until(`const e = [...document.querySelectorAll('.mode-choice input[type="radio"]')].find((e) => e.value === "test"); if (!e || e.disabled) return false; e.click(); return true;`);
    await app.sees("Знания актуальны", 30_000);
    await app.stop();
    const settings = join(data, "settings.json");
    const inTest = JSON.parse(readFileSync(settings, "utf8"));
    writeFileSync(settings, JSON.stringify({ ...inTest, mode: "normal" }));
    app = await start();
    await app.openSettings("Папка");
    const afterTest = await card("Другой проект", 15_000);
    check("тестовый режим последнюю папку не стирает", inTest.mode === "test" && afterTest, { режим: inTest.mode, папка: afterTest });

    await app.stop();
    renameSync(other, `${other} (перенесён)`);
    app = await start();
    const offered = await app.sees("Открыть папку проекта…", 15_000);
    const refused = await app.run(`return [...document.querySelectorAll('[role="alert"]')].map((e) => e.innerText);`);
    check("папки больше нет — окно предлагает выбрать другую, без ошибки", offered && refused.length === 0, { предложено: offered, ошибки: refused });
    await app.shot("folder-gone");
  } finally {
    await app.stop();
  }
});
