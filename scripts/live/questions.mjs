import { calls, check, happens, ownProject, prepare, scenario, standInsTake, start, wait } from "./lib.mjs";

/** The chat the questions are asked in is named by the first of them. */
const CHAT = "Какая скидка у гостя?";
const ANSWER = "Ответ подставного блокнота.";

/**
 * A question the notebook has not answered yet, or refused, is asked once and stays in its chat: through a reload,
 * which opens that chat again, and through another chat. A summary stopped right before a reload does not start again.
 */
await scenario(async () => {
  prepare({ mode: "normal" });
  const project = ownProject("zerno");
  let app = await start({ cwd: project });
  const asks = () => calls.since("ask-start").length;
  /* By where it stands, not by `innerText`, which holds what is scrolled out of sight too. */
  const turns = (question) =>
    app.run(`
      const pane = [...document.querySelectorAll(".chat-scroll")].find((e) => e.offsetParent);
      if (!pane) return [];
      const view = pane.getBoundingClientRect();
      const inSight = (e) => {
        const box = e?.getBoundingClientRect();
        return !!box && box.height > 0 && box.top >= view.top - 1 && box.bottom <= Math.min(view.bottom, innerHeight) + 1;
      };
      return [...pane.querySelectorAll(".chat-turn")]
        .filter((turn) => turn.querySelector(".chat-question")?.innerText === ${JSON.stringify(question)})
        .map((turn) => ({
          question: inSight(turn.querySelector(".chat-question")),
          waits: inSight(turn.querySelector(".chat-wait")),
          answer: turn.querySelector(".chat-answer-text")?.innerText ?? null,
          reason: turn.querySelector('[role="alert"]')?.innerText ?? null,
          reasonInSight: inSight(turn.querySelector('[role="alert"]')),
        }));`);
  const shownAs = async (name, question, fits, ms = 10_000) => {
    const end = Date.now() + ms;
    let seen;
    do {
      seen = await turns(question);
      if (seen.length === 1 && fits(seen[0])) break;
      await wait(60);
    } while (Date.now() < end);
    check(name, seen.length === 1 && fits(seen[0]), seen);
  };
  const waits = (turn) => turn.question && turn.waits;
  const answered = (turn) => turn.answer === ANSWER;
  const refused = (turn) => turn.question && turn.reasonInSight && turn.reason.includes("Блокнот недоступен");
  /* With the field empty «Спросить» is off anyway, so something is typed first. */
  const askingHeld = async () => {
    await app.fill('[placeholder="Вопрос о проекте"]', "Ещё вопрос", 15_000);
    await wait(100);
    return app.run(`return [...document.querySelectorAll("button")].find((e) => e.offsetParent && e.innerText.trim() === "Спросить")?.disabled ?? null;`);
  };
  /* The label of the button ends with the time the creation runs. */
  const STOP_SUMMARY = `[aria-label^="Остановить создание: Сводка"]`;
  const ask = async (question) => {
    calls.mark();
    await app.fill('[placeholder="Вопрос о проекте"]', question, 15_000);
    check(`«${question}» отправлен`, (await app.click("Спросить")) && (await happens(() => asks() === 1, 15_000)));
  };
  const title = () => app.run(`return document.querySelector(".center-title")?.innerText ?? null;`);
  const opens = async (name, chat) =>
    check(name, await app.until(`return document.querySelector(".center-title")?.innerText === ${JSON.stringify(chat)};`, 20_000), await title());
  /* A chat just made is the newest one until a question of this one is answered: a refused question is not kept. */
  const reload = async () => {
    check("окно перезагрузилось", await app.reload());
    await opens("открыт тот же чат", CHAT);
  };
  const openChat = () => app.click(CHAT, { ms: 20_000 });
  const leaveChat = async (question) => {
    check("открыт другой чат", await app.click("Новый чат"));
    await wait(500);
    check("чужой вопрос в нём не виден", (await turns(question)).length === 0, await turns(question));
  };
  try {
    check("разрешён Gemini Notebook", await app.click("Разрешить", { ms: 40_000 }));
    await app.click("Не сейчас", { ms: 6_000 });
    check("знания актуальны", await app.sees("Знания актуальны", 40_000));
    await ask(CHAT);
    check("первый ответ получен", await app.sees(ANSWER, 15_000));

    console.log("— F5, пока блокнот отвечает");
    let question = "Где хранится заказ?";
    standInsTake({ ask: 9_000 });
    await ask(question);
    await wait(400);
    await reload();
    await shownAs("после F5 вопрос виден и ждёт", question, waits);
    check("«Спросить» недоступна", (await askingHeld()) === true);
    await wait(4_000);
    check("блокнот спрошен один раз", asks() === 1, { вопросов: asks() });
    await app.shot("waiting-after-reload");
    await shownAs("ответ пришёл сам и стоит один раз", question, answered, 20_000);

    console.log("— другой чат и обратно");
    question = "Кто готовит заказ?";
    standInsTake({ ask: 8_000 });
    await ask(question);
    await leaveChat(question);
    await openChat();
    await shownAs("по возвращении вопрос виден и ждёт", question, waits);
    check("«Спросить» недоступна", (await askingHeld()) === true);
    await shownAs("ответ пришёл сам и стоит один раз", question, answered, 20_000);
    await wait(1_500);
    check("второй такой же строки нет", (await turns(question)).length === 1, await turns(question));

    console.log("— отказ после F5");
    question = "Когда закрывается кофейня?";
    standInsTake({ ask: 7_000, refuse: true });
    await ask(question);
    await wait(400);
    await reload();
    await shownAs("после F5 вопрос ждёт", question, waits);
    await shownAs("отказ: вопрос и причина видны", question, refused, 20_000);
    check("блокнот спрошен один раз", asks() === 1, { вопросов: asks() });
    await app.shot("refused-after-reload");
    await reload();
    await shownAs("после новой перезагрузки они на месте", question, refused, 20_000);

    console.log("— отказ, пока открыт другой чат");
    question = "Есть ли доставка?";
    standInsTake({ ask: 5_000, refuse: true });
    await ask(question);
    await leaveChat(question);
    check("блокнот отказал", await happens(() => calls.since("ask-end").length === 1, 15_000));
    await openChat();
    await shownAs("по возвращении вопрос и причина видны", question, refused);

    console.log("— отказ, пока окно загружалось");
    question = "Можно ли оплатить картой?";
    /* The login is checked for longer than the question takes, so the refusal comes before the window can ask. */
    standInsTake({ login: 2_500, ask: 1_500, refuse: true });
    await ask(question);
    calls.mark();
    await reload();
    check("окно проверило вход", await happens(() => calls.since("auth-end").length > 0, 20_000));
    check(
      "блокнот отказал, пока окно загружалось",
      calls.since("ask-end")[0]?.at <= calls.since("auth-end")[0]?.at,
      { отказ: calls.since("ask-end")[0]?.at, вход: calls.since("auth-end")[0]?.at },
    );
    await shownAs("вопрос и причина видны", question, refused, 20_000);
    check("второй раз блокнот не спрошен", asks() === 0, { вопросов: asks() });

    /* The login runs out only once the question waits in the reloaded window, or the window would ask for it first. */
    const loginRunsOutAfterReload = async (question, typed) => {
      standInsTake({ ask: 9_000 });
      await ask(question);
      await wait(400);
      await reload();
      await shownAs("после F5 вопрос ждёт", question, waits);
      if (typed !== "") await app.fill('[placeholder="Вопрос о проекте"]', typed, 15_000);
      standInsTake({ expired: true });
      check("окно говорит, что вход истёк", await app.until(`return document.querySelector(".startup-title")?.innerText.includes("истёк") ?? false;`, 20_000));
      /* The window may learn of the login before the notebook is done with the question: a login made then is live by the
         answer. And the app itself repeats a call turned away once, so only what is asked after the login counts. */
      const settles = Date.now() + 20_000;
      while ((await turns(question)).some((turn) => turn.waits) && Date.now() < settles) await wait(100);
      check("блокнот отказал из-за входа", calls.since("ask-end").length > 0 && !(await turns(question)).some((turn) => turn.waits), await turns(question));
      calls.mark();
      check("вход выполнен", (await app.click("Войти в браузере")) && (await app.until(`return document.querySelector(".startup-overlay") === null;`, 30_000)));
      await wait(3_000);
      check("после входа вопрос сам не ушёл", asks() === 0, { вопросов: asks() });
    };
    const field = () => app.run(`return [...document.querySelectorAll("#chat-question")].find((e) => e.offsetParent)?.value ?? null;`);

    console.log("— вход истёк после F5, поле пустое");
    question = "Есть ли завтраки?";
    await loginRunsOutAfterReload(question, "");
    check("вопрос вернулся в поле", (await field()) === question, await field());
    check("строки в чате нет", (await turns(question)).length === 0, await turns(question));

    console.log("— вход истёк после F5, в поле набран следующий вопрос");
    question = "Где взять меню?";
    await loginRunsOutAfterReload(question, "Что в меню?");
    check("набранное на месте", (await field()) === "Что в меню?", await field());
    await shownAs("вопрос и причина видны в чате", question, (turn) => turn.question && turn.reasonInSight && turn.reason.includes("истёк"));
    await app.shot("login-expired-field-taken");

    console.log("— «Стоп» у сводки и сразу F5");
    standInsTake({ ask: 9_000 });
    calls.mark();
    check("«Сводка» нажата", await app.click("Сводка"));
    check("блокнот делает сводку", await happens(() => asks() === 1, 15_000));
    check("«Стоп» нажат", await app.until(`const e = document.querySelector('${STOP_SUMMARY}'); e?.click(); return e !== null;`));
    await reload();
    await wait(4_000);
    check("сводка не началась заново", asks() === 1, { вопросов: asks() });
    check("и не идёт", await app.run(`return document.querySelector('${STOP_SUMMARY}') === null;`));

    console.log("— программу закрыли и открыли");
    await app.stop();
    app = await start({ cwd: project });
    await opens("открыт самый новый чат", "Новый чат");
    check("неожиданных вызовов нет", calls.all().every(({ event }) => event !== "unexpected"), calls.all().filter(({ event }) => event === "unexpected"));
  } finally {
    await app.stop();
  }
});
