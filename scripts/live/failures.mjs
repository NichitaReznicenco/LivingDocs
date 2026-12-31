import { mkdirSync, readdirSync, rmSync } from "node:fs";
import { join } from "node:path";
import { calls, check, data, happens, ownProject, prepare, scenario, standInsTake, start, wait } from "./lib.mjs";

const COST = "Расходует дневной лимит Gemini Notebook";
const MEDIA = ["Инфографика", "Подкаст", "Видео"];

/**
 * What the notebook answered or refused is not lost: a chat that cannot be written, a window reloaded under media, a
 * summary or a document.
 */
await scenario(async () => {
  prepare({ mode: "normal" });
  const project = ownProject("zerno");
  const app = await start({ cwd: project });
  const titles = () =>
    app.run(`return ${JSON.stringify(MEDIA)}.map((name) => [...document.querySelectorAll("button")].find((e) => e.offsetParent && e.getAttribute("aria-label") === name)?.title ?? null);`);
  const alerts = () => app.run(`return [...document.querySelectorAll('[role="alert"]')].map((e) => e.innerText);`);
  const runEnds = () => app.run(`return [...document.querySelectorAll('[aria-label^="Итог запуска"]')].map((e) => e.innerText);`);
  /* Another dialog, the one asking to let Claude Code read the project, may be on the screen too. */
  const DOC_WINDOW = `document.querySelector('[role="dialog"][aria-label="Документ из этого чата"]')`;
  const docWindow = () =>
    app.run(`const w = ${DOC_WINDOW}; return w && { words: w.innerText, file: w.querySelector("input:checked[aria-label$='.md']")?.getAttribute("aria-label") ?? null };`);
  /* `Page.reload` may answer before the old page is gone, where what is waited for after it may stand already. */
  const reload = async () => {
    await app.run(`window.beforeReload = true;`);
    await app.send("Page.reload");
    check("окно перезагрузилось", await app.until(`return window.beforeReload === undefined;`, 20_000));
  };
  try {
    check("разрешён Gemini Notebook", await app.click("Разрешить", { ms: 40_000 }));
    check("знания актуальны", await app.sees("Знания актуальны", 40_000));

    const costs = await titles();
    check("у медиа назван расход лимита", costs.every((title) => title?.includes(COST)), costs);

    const fonts = await app.run(`
      const refused = [];
      document.addEventListener("securitypolicyviolation", (e) => refused.push(e.violatedDirective + " " + e.blockedURI));
      const faces = await Promise.all([...document.fonts].map((face) => face.load().then(() => "ok", (e) => String(e))));
      return { шрифтов: faces.length, "не загрузилось": faces.filter((face) => face !== "ok").length, отказы: refused };`);
    check("все встроенные шрифты загружаются", fonts.шрифтов > 0 && fonts["не загрузилось"] === 0 && fonts.отказы.length === 0, fonts);

    console.log("— чат не записался");
    standInsTake({ ask: 4_000 });
    calls.mark();
    await app.fill('[placeholder="Вопрос о проекте"]', "Какая скидка у гостя?");
    check("вопрос отправлен", await app.click("Спросить"));
    check("блокнот думает", await happens(() => calls.since("ask-start").length === 1));
    const chats = join(data, "discussions", "notebooklm");
    const record = join(chats, readdirSync(chats).find((name) => name.endsWith(".json")));
    rmSync(record);
    mkdirSync(record);
    check("ответ показан", await app.sees("Ответ подставного блокнота", 15_000));
    const told = await alerts();
    check("сказано, что он не сохранён и почему", told.some((words) => words.includes("Ответ не сохранён в чате") && words.includes("Причина")), told);
    await app.shot("not-kept");
    rmSync(record, { recursive: true });

    console.log("— медиа не получилось, пока окно перезагружали");
    standInsTake({ media: 9_000 });
    calls.mark();
    check("«Подкаст» нажат", await app.click("Подкаст"));
    check("блокнот делает подкаст", await happens(() => calls.since("media-start").length === 1));
    await reload();
    check("окно подхватило идущий подкаст", await app.sees("Остановить создание: Подкаст", 20_000));
    check("блокнот отказал", await happens(() => calls.since("media-end").length === 1, 20_000));
    check("окно говорит, что не получилось и почему", await app.sees("подкаст не сгенерирован", 10_000), await alerts());
    await app.shot("media-failed");

    await reload();
    check("после новой перезагрузки причина на месте", await app.sees("подкаст не сгенерирован", 20_000));
    calls.mark();
    await app.click("Видео");
    await happens(() => calls.since("media-start").length === 1);
    await wait(300);
    check("новая генерация её убирает", !(await alerts()).some((words) => words.includes("подкаст не сгенерирован")), await alerts());

    console.log("— сводка не получилась, пока окно перезагружали");
    standInsTake({});
    calls.mark();
    await app.fill('[placeholder="Вопрос о проекте"]', "Какая скидка у гостя?");
    check("в чате есть о чём писать документ", (await app.click("Спросить")) && (await happens(() => calls.since("ask-end").length === 1)));

    standInsTake({ ask: 9_000, refuse: true });
    calls.mark();
    check("«Сводка» нажата", await app.click("Сводка"));
    check("блокнот делает сводку", await happens(() => calls.since("ask-start").length === 1));
    await reload();
    check("окно подхватило идущую сводку", await app.sees("Остановить создание: Сводка", 20_000));
    check("блокнот отказал в сводке", await happens(() => calls.since("ask-end").length === 1, 20_000));
    check("окно говорит, что сводка не получилась и почему", await app.sees("Сводка. Блокнот недоступен", 10_000), await runEnds());
    await app.shot("summary-failed");

    await reload();
    check("после новой перезагрузки причина у сводки на месте", await app.sees("Сводка. Блокнот недоступен", 20_000), await runEnds());
    standInsTake({ ask: 4_000 });
    calls.mark();
    await app.click("Сводка");
    await happens(() => calls.since("ask-start").length === 1);
    await wait(300);
    check("новая сводка её убирает", !(await runEnds()).some((words) => words.includes("Блокнот недоступен")), await runEnds());
    check("новая сводка готова", await happens(() => calls.since("ask-end").length === 1, 20_000));

    console.log("— документ не получился, пока окно перезагружали");
    standInsTake({ ask: 9_000, refuse: true });
    calls.mark();
    check("«Документ» нажат", await app.click("Документ", { ms: 30_000 }));
    check(
      "выбран файл",
      await app.until(`const e = ${DOC_WINDOW}?.querySelector('input[aria-label="docs/architecture.md"]'); e?.click(); return e != null;`, 8_000),
    );
    await app.run(`${DOC_WINDOW}?.querySelector('button[type="submit"]')?.click();`);
    check("блокнот пишет документ", await happens(() => calls.since("ask-start").length === 1));
    await reload();
    check("окно подхватило идущий документ", await app.sees("Остановить создание: Документ", 20_000));
    check("блокнот отказал в документе", await happens(() => calls.since("ask-end").length === 1, 20_000));
    /* The window opens before the list of the files it offers is read. */
    check("открылось окно документа", await app.until(`return ${DOC_WINDOW}?.querySelector("input:checked[aria-label$='.md']") != null;`, 10_000));
    const refused = await docWindow();
    check("в нём выбранный файл и причина", refused?.file === "docs/architecture.md" && refused.words.includes("Блокнот недоступен"), refused);
    await app.shot("document-failed");

    await app.run(`${DOC_WINDOW}?.querySelector('[aria-label="Закрыть"]')?.click();`);
    await reload();
    check("чат прочитан после перезагрузки", await app.sees("Ответ подставного блокнота", 40_000));
    await wait(2_000);
    check("закрытое окно документа не возвращается", (await docWindow()) === null, await docWindow());
    check("неожиданных вызовов нет", calls.all().every(({ event }) => event !== "unexpected"), calls.all().filter(({ event }) => event === "unexpected"));
  } finally {
    await app.stop();
  }
});
