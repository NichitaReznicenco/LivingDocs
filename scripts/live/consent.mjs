import { spawn } from "node:child_process";
import { appendFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { alive, calls, check, env, exe, happens, ownProject, prepare, scenario, standInsTake, start, wait } from "./lib.mjs";

/** The consent for Gemini Notebook withdrawn in the middle of a sync, of the hook's sync, of a summary, an analysis and a draft. */
await scenario(async () => {
  prepare({ mode: "normal" });
  const project = ownProject("zerno");
  standInsTake({ add: 1500, ask: 20000 });
  const app = await start({ cwd: project });
  const edit = () => {
    for (const file of ["README.md", "CONTEXT.md", "docs/architecture.md"]) appendFileSync(join(project, file), `\nПравка ${Date.now()}.\n`);
  };
  const turn = (name, on) =>
    app.until(`const e = [...document.querySelectorAll('[role="switch"]')].find((e) => e.innerText.startsWith(${JSON.stringify(name)})); if (!e || e.disabled || e.getAttribute("aria-checked") !== ${JSON.stringify(String(!on))}) return false; e.click(); return true;`);
  const allow = async () => {
    await app.openSettings("Разрешения");
    await turn("Gemini Notebook", true);
    await app.click("Закрыть");
    return app.sees("Знания актуальны", 40000);
  };
  const told = () =>
    app.run(`return { notice: [...document.querySelectorAll(".stop-notice span")].map((e) => e.innerText), alerts: [...document.querySelectorAll('[role="alert"]')].map((e) => e.innerText), ended: [...document.querySelectorAll(".feed-notice [role=status]")].map((e) => e.innerText), again: [...document.querySelectorAll(".feed-notice button")].map((e) => (e.disabled ? "неактивна" : "активна")) };`);
  try {
    console.log("— первая синхронизация");
    check("разрешён Gemini Notebook", await app.click("Разрешить", 40000));
    await app.openSettings("Разрешения");
    await happens(() => calls.since("add-start").length === 3);
    const third = calls.since("add-start").length;
    check("разрешение снято посреди пакета", await turn("Gemini Notebook", false), { начато: third, закончено: calls.since("add-end").length });
    const startedAtOff = calls.since("add-start").length;
    await wait(7000);
    check("начатый пакет закончен, следующий не отправлен", startedAtOff < 8 && calls.since("add-start").length === startedAtOff && calls.since("add-end").length === startedAtOff, { начато: calls.since("add-start").length, закончено: calls.since("add-end").length, "в блокноте": calls.sources() });
    await app.click("Закрыть");
    check("окно: знания не отправляются", await app.sees("Знания не отправляются"));
    await app.shot("withdrawn-mid-sync");

    standInsTake({ add: 0, ask: 20000 });
    check("разрешение вернули — остальное дослано", await allow(), calls.sources());
    check("дублей нет", calls.twice().length === 0 && calls.sources().length > startedAtOff, { пакетов: calls.sources().length, дубли: calls.twice() });

    console.log("— замена изменённых пакетов");
    const before = calls.sources().length;
    await app.openSettings("Разрешения");
    await turn("Gemini Notebook", false);
    edit();
    standInsTake({ add: 2500, ask: 20000 });
    calls.mark();
    await turn("Gemini Notebook", true);
    await happens(() => calls.since("add-start").length === 1);
    await wait(400);
    check("разрешение снято посреди замены", await turn("Gemini Notebook", false), { начато: calls.since("add-start").map(({ title }) => title) });
    await wait(7000);
    check("пакет заменён целиком: прежняя версия удалена", calls.since("add-start").length === 1 && calls.since("delete").length === 1 && calls.twice().length === 0 && calls.sources().length === before, { отправлено: calls.since("add-end").map(({ title }) => title), удалено: calls.since("delete").map(({ title }) => title), дубли: calls.twice() });
    await app.click("Закрыть");

    console.log("— синхронизация хука, отдельным процессом");
    standInsTake({ add: 0, ask: 20000 });
    check("после возврата разрешения знания актуальны", await allow());
    edit();
    standInsTake({ add: 2500, ask: 20000 });
    calls.mark();
    const hook = spawn(join(dirname(exe), "livingdocs-cli.exe"), ["sync", project], { env, stdio: ["ignore", "pipe", "pipe"] });
    let words = "";
    for (const pipe of [hook.stdout, hook.stderr]) pipe.on("data", (chunk) => (words += chunk));
    const ended = new Promise((r) => hook.on("exit", (code) => r(code)));
    await happens(() => calls.since("add-start").length === 1);
    await app.openSettings("Разрешения");
    check("разрешение снято в окне, пока идёт хук", await turn("Gemini Notebook", false), { начато: calls.since("add-start").length });
    const code = await ended;
    check("хук закончил начатый пакет и остановился", code !== 0 && calls.since("add-start").length === 1 && calls.since("add-end").length === 1 && calls.twice().length === 0, { код: code, отправлено: calls.since("add-end").length, сказал: words.trim() });
    await app.click("Закрыть");

    console.log("— сводка");
    standInsTake({ add: 0, ask: 20000 });
    await allow();
    calls.mark();
    check("«Сводка» нажата", await app.click("Сводка"));
    check("вопрос блокноту идёт", await happens(() => calls.since("ask-start").length === 1));
    await app.openSettings("Разрешения");
    let at = Date.now();
    check("разрешение снято", await turn("Gemini Notebook", false));
    const pid = calls.since("ask-start")[0]?.pid;
    await happens(() => !alive(pid), 25000);
    check("вопрос прерван сразу", calls.since("ask-end").length === 0 && Date.now() - at < 3000, { "жил после отзыва, мс": Date.now() - at });
    await app.sees("Сводка: создание отменено", 5000);
    let said = await told();
    check("окно: «Создание отменено», ошибки нет", said.ended.some((text) => text.includes("Сводка: создание отменено")) && said.again.every((again) => again === "неактивна") && said.alerts.length === 0, said);
    await app.shot("summary-stopped");
    await app.click("Закрыть");
    await app.shot("summary-stopped-settings-closed");

    console.log("— сверка: вопросы");
    await allow();
    calls.mark();
    check("«Сверка» нажата", await app.click("Сверка"));
    check("вопрос блокноту идёт", await happens(() => calls.since("ask-start").length === 1));
    await app.openSettings("Разрешения");
    at = Date.now();
    check("разрешение снято", await turn("Gemini Notebook", false));
    const asked = calls.since("ask-start")[0]?.pid;
    await happens(() => !alive(asked), 25000);
    check("вопрос прерван сразу", calls.since("ask-end").length === 0 && Date.now() - at < 3000, { "жил после отзыва, мс": Date.now() - at });
    await app.sees("Сверка: создание отменено", 5000);
    said = await told();
    check("окно: «Создание отменено», ошибки нет", said.ended.some((text) => text.includes("Сверка: создание отменено")) && said.again.every((again) => again === "неактивна") && said.alerts.length === 0, said);
    await app.click("Закрыть");

    console.log("— сверка: окно перезагружено, пока она идёт");
    await allow();
    calls.mark();
    await app.click("Сверка");
    check("вопрос блокноту идёт", await happens(() => calls.since("ask-start").length === 1));
    await app.send("Page.reload");
    check("окно подхватило идущую «Сверку»", await app.sees("Остановить создание: Сверка", 20000));
    await app.openSettings("Разрешения");
    check("разрешение снято", await turn("Gemini Notebook", false));
    await app.sees("Сверка: создание отменено", 5000);
    said = await told();
    check("окно: создание отменено, а не готово", said.ended.some((text) => text.includes("Сверка: создание отменено")) && said.alerts.length === 0, said);
    await app.shot("reloaded-stopped");
    await app.click("Закрыть");

    console.log("— сверка: ещё синхронизирует проект");
    await allow();
    edit();
    standInsTake({ add: 2500, ask: 20000 });
    calls.mark();
    check("«Сверка» нажата", await app.click("Сверка"));
    check("идёт первый пакет", await happens(() => calls.since("add-start").length === 1));
    await app.openSettings("Разрешения");
    check("разрешение снято", await turn("Gemini Notebook", false));
    await wait(7000);
    check("пакет закончен целиком, вопросов нет", calls.since("add-start").length === 1 && calls.since("add-end").length === 1 && calls.since("ask-start").length === 0 && calls.twice().length === 0, { начато: calls.since("add-start").length, закончено: calls.since("add-end").length, вопросов: calls.since("ask-start").length, дубли: calls.twice() });
    said = await told();
    check("окно: создание отменено, ошибки нет", said.ended.length === 1 && said.ended[0].includes("Сверка: создание отменено") && said.alerts.length === 0, said);
    await app.click("Закрыть");

    console.log("— название чата после прерванного задания");
    standInsTake({ add: 0, ask: 0 });
    await allow();
    await app.click("Предложить правки…", 20000);
    await app.until(`
      const area = document.querySelector("form.chat-task textarea");
      if (!area) return false;
      Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value").set.call(area, "Поставь скидку 10%");
      area.dispatchEvent(new Event("input", { bubbles: true }));
      return true;`);
    calls.mark();
    await app.click("Предложить правки");
    await app.click("Разрешить и продолжить", 1500);
    check("прогон правок идёт", await happens(() => calls.since("edits-start").length === 1));
    const headed = `return document.querySelector("main h1")?.innerText ?? document.querySelector("h1")?.innerText ?? null;`;
    const nameBefore = await app.run(headed);
    await app.openSettings("Разрешения");
    await turn("Claude Code", false);
    await app.click("Закрыть");
    await wait(1500);
    const nameAfter = await app.run(headed);
    check("чат назван по заданию без перезагрузки", nameAfter?.includes("Поставь скидку 10%"), { было: nameBefore, стало: nameAfter });
    await app.shot("chat-named");
    console.log("— документ");
    await app.until(`
      const area = [...document.querySelectorAll("textarea, input")].find((e) => e.placeholder === "Вопрос о проекте");
      if (!area || area.disabled) return false;
      Object.getOwnPropertyDescriptor(Object.getPrototypeOf(area), "value").set.call(area, "Какая скидка у гостя?");
      area.dispatchEvent(new Event("input", { bubbles: true }));
      return true;`);
    await app.click("Спросить");
    check("ответ получен", await app.sees("Ответ подставного блокнота", 15000));
    standInsTake({ add: 0, ask: 20000 });
    calls.mark();
    check("«Документ» нажат", await app.click("Документ"));
    await app.until(`const e = document.querySelector('[role="dialog"] input[aria-label="docs/architecture.md"]'); e?.click(); return e !== null;`, 8000);
    await app.shot("document");
    check("«Оформить» нажата", await app.click("Оформить", 5000));
    check("вопрос блокноту идёт", await happens(() => calls.since("ask-start").length === 1, 15000));
    at = Date.now();
    const drafting = calls.since("ask-start")[0]?.pid;
    await app.click("Свернуть", 3000);
    await app.openSettings("Разрешения");
    at = Date.now();
    check("разрешение снято", await turn("Gemini Notebook", false));
    await happens(() => !alive(drafting), 25000);
    check("вопрос прерван сразу", drafting !== undefined && calls.since("ask-end").length === 0 && Date.now() - at < 3000, { "жил после отзыва, мс": Date.now() - at });
    await wait(700);
    said = await told();
    check("окно: создание отменено, ошибки нет", said.notice.some((text) => text.includes("создание отменено")) && said.alerts.length === 0, said);
    await app.shot("document-stopped");
    check("неожиданных вызовов нет", calls.all().every(({ event }) => event !== "unexpected"), calls.all().filter(({ event }) => event === "unexpected"));
  } finally {
    await app.stop();
  }
});
