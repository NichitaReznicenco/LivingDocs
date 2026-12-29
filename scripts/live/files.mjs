import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { check, prepare, read, scenario, start, testProject, wait } from "./lib.mjs";

/** Files read and edited in the test mode: highlighting, line numbers, a cited quote, a syntax error, unsaved edits. */
await scenario(async () => {
  prepare({ mode: "test" });
  const app = await start();
  try {
    await app.sees("Знания актуальны", 30000);
    const discount = join(testProject, "src/discount.ts");

    await app.click("Что сейчас с проектом?");
    const cited = await app.until(`const all = [...document.querySelectorAll("button.footnote")].filter((e) => e.offsetParent); return all.length > 0 && all.map((e) => e.className + " " + e.getAttribute("aria-label"));`, 15000);
    let opened = null;
    for (let i = 0; i < (cited?.length ?? 0) && !opened; i++) {
      await app.run(`[...document.querySelectorAll("button.footnote")].filter((e) => e.offsetParent)[${i}].click();`);
      const path = await app.until(`const e = document.querySelector(".modal--file .modal-path"); const looks = [...document.querySelectorAll('.modal--file [role="radio"]')].map((e) => e.innerText); return e && looks.includes("Исходник") ? e.innerText : null;`, 2500);
      if (path) opened = path;
      else await app.click("Закрыть", { ms: 1500 });
    }
    await app.click("Исходник");
    const source = await app.until(`
      const root = document.querySelector('.modal--file .modal-text--source:not([hidden])');
      if (!root) return null;
      const marks = $$(".modal--file mark").map((e) => e.textContent).filter(Boolean);
      const colours = new Set($$(".modal--file .cm-line span").map((e) => getComputedStyle(e).color));
      return marks.length > 0 && colours.size > 1 ? { marks: marks.slice(0, 2), colours: colours.size } : null;`);
    check("сноска на Markdown, исходник раскрашен, цитата подсвечена", opened !== null && source, { файл: opened, ...source });
    await app.shot("cited");
    await app.click("Закрыть");

    await app.openFile("src/discount.ts");
    await wait(500);
    const code = await app.run(`
      const numbers = $$(".modal--file .cm-lineNumbers .cm-gutterElement").map((e) => e.textContent).filter(Boolean);
      const colours = new Set($$(".modal--file .cm-line span").map((e) => getComputedStyle(e).color));
      return { строк: $$(".modal--file .cm-line").length, номера: numbers.slice(-3), цветов: colours.size };`);
    check("код с подсветкой и номерами строк", code.номера.includes("9") && code.цветов > 2, code);
    await app.shot("code");

    await app.typeOver("0.15", "0.12", "REGULAR_DISCOUNT = 0.15");
    const dirty = await app.run(`return document.querySelector('[aria-label="Правки"]')?.innerText;`);
    const changed = await app.run(`return $$(".modal--file .is-changed").length;`);
    const pressed = Date.now();
    await app.click("Сохранить");
    const saved = await app.until(`return document.querySelector('[aria-label="Правки"]')?.innerText.includes("Сохранено");`);
    check("скидка изменена в окне и записана в файл", saved && read(discount).includes("REGULAR_DISCOUNT = 0.12;") && !read(discount).includes("0.15"), { до: dirty, "отмечено строк": changed, "сохранялось, мс": Date.now() - pressed, "в файле": read(discount).split("\n")[3] });

    const whole = await app.editor();
    await app.typeOver(")", "", "sum * REGULAR_DISCOUNT)");
    const broken = await app.until(`
      const spot = $1(".modal--file .cm-content .problem");
      const told = document.querySelector(".problems-told")?.innerText;
      return spot && told ? { подчёркнуто: spot.textContent, класс: spot.className, сказано: told } : null;`);
    await app.shot("broken-as-typed");
    await app.click("Проблемы: 1 ▾", { ms: 1500 });
    await app.run(`document.querySelector(".problems-row, .problems-told")?.click();`);
    const inserted = await app.until(`const e = [...document.querySelectorAll(".problem-insert")].find((e) => e.offsetParent); e?.click(); return e?.innerText;`);
    await wait(700);
    const fixed = await app.editor();
    check("ошибка подчёркнута сразу, «Вставить» возвращает скобку", broken && inserted && fixed === whole, { ...broken, кнопка: inserted, "текст прежний": fixed === whole });

    await app.typeOver("0.12", "0.11", "REGULAR_DISCOUNT = 0.12");
    await app.click("Закрыть");
    const asked = await app.until(`const e = document.querySelector('[role="alertdialog"]'); return e && { текст: e.innerText };`);
    await app.shot("unsaved");
    await app.click("Вернуться");
    const kept = (await app.editor()).includes("0.11");
    await app.click("Закрыть");
    await app.click("Не сохранять");
    await wait(300);
    const closed = await app.run(`return document.querySelector(".modal--file") === null;`);
    check("окно с правкой спрашивает: «Вернуться» оставляет правку, «Не сохранять» закрывает", asked?.текст.includes("несохранённые правки") && kept && closed && read(discount).includes("0.12"), { ...asked, "правка осталась": kept, закрыто: closed });

    const bad = "const rate = (1 + 2;\nexport const other = rate;\n";
    writeFileSync(join(testProject, "src/broken.ts"), bad);
    const listed = await app.until(`return document.querySelector('[data-path="src/broken.ts"]') !== null;`, 1000);
    if (!listed) {
      writeFileSync(join(testProject, "src/tips.ts"), read(join(testProject, "src/tips.ts")) + bad);
    }
    await app.openFile(listed ? "src/broken.ts" : "src/tips.ts");
    const found = await app.until(`
      const spot = $1(".modal--file .cm-content .problem");
      const told = document.querySelector(".problems-told")?.innerText;
      return spot && told ? { подчёркнуто: spot.textContent, линия: getComputedStyle(spot).textDecorationLine, сказано: told } : null;`);
    check("ошибка синтаксиса подчёркнута и названа в панели", found, found);
    await app.shot("broken-on-disk");
    await app.click("Закрыть");

    const table = join(testProject, "docs/architecture.md");
    writeFileSync(table, read(table) + "\n| Гость | Скидка |\n|---|---|\n| новый | 0% |\n| постоянный гость | 10% |\n");
    await app.openFile("docs/architecture.md");
    await app.click("Исходник");
    await wait(500);
    const crooked = await app.editor();
    await app.click("Оформить");
    await app.until(`return $$(".modal--file .cm-line").some((line) => line.textContent.startsWith("| новый  "));`);
    const straight = await app.editor();
    await app.shot("formatted");
    const widths = new Set(straight.split("\n").filter((line) => /^\| (Гость|новый|постоянный)/.test(line)).map((line) => line.length));
    await app.run(`$1(".modal--file .cm-content").focus();`);
    await app.key("z", 90, 2);
    await wait(500);
    const back = await app.editor();
    check("«Оформить» выравнивает таблицу, Ctrl+Z возвращает", straight !== crooked && widths.size === 1 && back === crooked, { "строки таблицы": straight.split("\n").filter((line) => /^\| (Гость|новый|постоянный)/.test(line)), "вернулось как было": back === crooked });
  } finally {
    await app.stop();
  }
});
