import { mkdirSync, readdirSync, rmSync } from "node:fs";
import { join } from "node:path";
import { calls, check, data, happens, ownProject, prepare, scenario, standInsTake, start, wait } from "./lib.mjs";

const COST = "Расходует дневной лимит Gemini Notebook";
const MEDIA = ["Инфографика", "Подкаст", "Видео"];

/** What the notebook answered or refused is not lost: a chat that cannot be written, a window reloaded under media. */
await scenario(async () => {
  prepare({ mode: "normal" });
  const project = ownProject("zerno");
  const app = await start({ cwd: project });
  const titles = () =>
    app.run(`return ${JSON.stringify(MEDIA)}.map((name) => [...document.querySelectorAll("button")].find((e) => e.offsetParent && e.getAttribute("aria-label") === name)?.title ?? null);`);
  const alerts = () => app.run(`return [...document.querySelectorAll('[role="alert"]')].map((e) => e.innerText);`);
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
    await app.send("Page.reload");
    check("окно подхватило идущий подкаст", await app.sees("Остановить создание: Подкаст", 20_000));
    check("блокнот отказал", await happens(() => calls.since("media-end").length === 1, 20_000));
    check("окно говорит, что не получилось и почему", await app.sees("подкаст не сгенерирован", 10_000), await alerts());
    await app.shot("media-failed");

    await app.send("Page.reload");
    check("после новой перезагрузки причина на месте", await app.sees("подкаст не сгенерирован", 20_000));
    calls.mark();
    await app.click("Видео");
    await happens(() => calls.since("media-start").length === 1);
    await wait(300);
    check("новая генерация её убирает", !(await alerts()).some((words) => words.includes("подкаст не сгенерирован")), await alerts());
    check("неожиданных вызовов нет", calls.all().every(({ event }) => event !== "unexpected"), calls.all().filter(({ event }) => event === "unexpected"));
  } finally {
    await app.stop();
  }
});
