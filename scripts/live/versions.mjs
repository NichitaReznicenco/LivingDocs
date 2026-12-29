import { join } from "node:path";
import { check, prepare, read, scenario, start, testProject, wait } from "./lib.mjs";

/** The client's letter and its versions; the program closed by its cross with an edit not saved. */
await scenario(async () => {
  prepare({ mode: "test" });
  const app = await start();
  const letter = join(testProject, "docs/client/originals/brief.md");
  const versions = () => app.run(`return [...document.querySelectorAll('aside[aria-label="Версии"] li')].map((e) => e.innerText.replace(/\\s+/g, " "));`);
  try {
    await app.sees("Знания актуальны", 30000);
    const came = read(letter);
    await app.openFile("docs/client/originals/brief.md");
    await app.click("Исходник", {});
    await wait(400);
    await app.typeOver("на десять столиков", "на двенадцать столиков", "на десять столиков");
    await app.click("Сохранить");
    await app.until(`return document.querySelectorAll('aside[aria-label="Версии"] li').length >= 2;`);
    const afterEdit = await versions();
    await app.shot("edited-letter");
    check("письмо исправлено, справа новая версия и «Как пришло»", read(letter).includes("на двенадцать столиков") && afterEdit.length >= 2 && afterEdit.at(-1).startsWith("Как пришло"), { версии: afterEdit });

    await app.until(`const e = [...document.querySelectorAll('aside[aria-label="Версии"] li button')].find((e) => e.innerText.startsWith("Как пришло")); e?.click(); return e !== undefined;`);
    await app.click("Вернуть эту версию");
    await app.until(`return document.querySelector('[aria-label="Правки"]')?.innerText.includes("Версия возвращена");`);
    await app.until(`return document.querySelectorAll('aside[aria-label="Версии"] li').length >= 3;`);
    const afterRestore = await versions();
    await app.shot("restored-letter");
    check("письмо снова как пришло, правка осталась в списке", read(letter) === came && afterRestore.some((name) => name.startsWith("Правка 1")) && afterRestore.at(-1).startsWith("Как пришло"), { "письмо прежнее": read(letter) === came, версии: afterRestore });
    await app.click("Закрыть");

    const discount = join(testProject, "src/discount.ts");
    const before = read(discount);
    await app.openFile("src/discount.ts");
    await app.typeOver("0.15", "0.10", "REGULAR_DISCOUNT = 0.15");
    app.cross();
    const asked = await app.until(`const e = document.querySelector('[role="alertdialog"]'); return e && { текст: e.innerText };`);
    await app.shot("closing-unsaved");
    const waits = !app.gone && read(discount) === before;
    await app.click("Вернуться");
    await wait(500);
    const stays = !app.gone && (await app.editor()).includes("0.10");
    app.cross();
    await app.until(`return document.querySelector('[role="alertdialog"]') !== null;`);
    await app.click("Сохранить", { role: '[role="alertdialog"] button' });
    for (let i = 0; i < 60 && !app.gone; i++) await wait(100);
    check("крестик спрашивает; «Вернуться» оставляет окно, «Сохранить» пишет файл и закрывает", asked?.текст.includes("несохранённые правки") && waits && stays && app.gone && read(discount).includes("REGULAR_DISCOUNT = 0.10;"), { ...asked, "ждёт ответа": waits, "«Вернуться» оставило": stays, "программа закрылась": app.gone, "в файле": read(discount).split("\n")[3] });
  } finally {
    await app.stop();
  }
});
