import { describe, expect, it } from "vitest";

import { summaryParts } from "./summarySteps";

const saved = (next: string) =>
  [
    "# Сводка проекта",
    "- Составлена: 2026-12-23 08:37 +02:00",
    "## Что просили",
    "- Скидку 10%.\n- Доставку вынес за рамки.",
    "## Что сделано",
    "Код считает скидку.",
    "## Что расходится",
    "- Скидка.\n  - в архитектуре 5%\n  - в коде 15%\n- Оплата картой.",
    "## Что дальше",
    next,
    "",
  ].join("\n\n");

const stepsOf = (next: string) => summaryParts(saved(next))?.steps;

describe("the steps of a summary (С5)", () => {
  it("makes a step of each item of the numbered list: what to do, then why", () => {
    const next = "1. Согласовать скидку. 10%, 5% или 15%: слои говорят разное.\n2. Добавить оплату картой. Её ждут.\n3. Сверить снова";

    expect(stepsOf(next)).toEqual([
      { title: "Согласовать скидку", why: "10%, 5% или 15%: слои говорят разное." },
      { title: "Добавить оплату картой", why: "Её ждут." },
      { title: "Сверить снова", why: "" },
    ]);
  });

  it("takes bold words at the start of an item for what to do, whatever parts them from the reason", () => {
    expect(stepsOf("1. **Согласовать скидку** — слои говорят разное.\n2. **Добавить оплату.** Её ждут.")).toEqual([
      { title: "Согласовать скидку", why: "слои говорят разное." },
      { title: "Добавить оплату", why: "Её ждут." },
    ]);
  });

  it("keeps a nested list with its item, and does not end what to do at a number or a file name", () => {
    expect(stepsOf("1. Поднять скидку до 1.5 в src/discount.ts. Причины:\n   - заказчик\n   - код\n2. Готово.")).toEqual([
      { title: "Поднять скидку до 1.5 в src/discount.ts", why: "Причины:\n- заказчик\n- код" },
      { title: "Готово", why: "" },
    ]);
  });

  it.each([
    ["plain text", "Сначала согласовать скидку, затем добавить оплату картой."],
    ["bullets of a summary made before the steps were asked for", "- Согласовать скидку.\n- Добавить оплату."],
  ])("makes one step of the whole section without a numbered list: %s (С5а)", (_, next) => {
    expect(stepsOf(next)).toEqual([{ title: null, why: next }]);
  });

  it.each([
    [
      "a subsection after the steps",
      "1. Сверка.\n2. Решения.\n\n### Что решить\n\n- Нужна ли оплата картой.",
      { intro: "", steps: [["Сверка", ""], ["Решения", ""]], rest: "### Что решить\n\n- Нужна ли оплата картой." },
    ],
    [
      "a subsection with steps of its own",
      "1. Сверка.\n\n### Потом\n\n1. Сборка.",
      { intro: "", steps: [["Сверка", ""]], rest: "### Потом\n\n1. Сборка." },
    ],
    [
      "a paragraph between the steps",
      "1. Сверка.\n\nПосле неё:\n\n2. Решения.",
      { intro: "", steps: [["Сверка", "После неё:"], ["Решения", ""]], rest: "" },
    ],
    [
      "a code block between the steps",
      "1. Запустите:\n\n```\nnpm test\n```\n\n2. Проверьте.",
      { intro: "", steps: [["Запустите", "```\nnpm test\n```"], ["Проверьте", ""]], rest: "" },
    ],
    [
      "bullets under a step",
      "1. Решения:\n- медиа;\n- хук.\n2. Сборка.",
      { intro: "", steps: [["Решения", "- медиа;\n- хук."], ["Сборка", ""]], rest: "" },
    ],
    [
      "an introduction",
      "Главное — сроки.\n\n1. Сверка.",
      { intro: "Главное — сроки.", steps: [["Сверка", ""]], rest: "" },
    ],
  ])("loses nothing of the section: %s", (_, next, shown) => {
    const { intro, steps, rest } = summaryParts(saved(next))!;

    expect({ intro, steps: steps.map(({ title, why }) => [title, why]), rest }).toEqual(shown);
  });

  it("finds a step right under a line of text, which Markdown takes for more of that text", () => {
    expect(stepsOf("1. Сверка.\n\nПосле неё:\n2. Решения. Их ждут.\n3. Сборка.\n\nВ декабре\n2026. Год сдачи.")).toEqual([
      { title: "Сверка", why: "После неё:" },
      { title: "Решения", why: "Их ждут." },
      { title: "Сборка", why: "В декабре\n2026. Год сдачи." },
    ]);
  });

  it("finds a step after a code block set in by spaces, which Markdown takes for a paragraph", () => {
    expect(stepsOf("1. Запустите.\n\nТак:\n\n    npm test\n\n2. Проверьте. Всё зелёное.\n   - окно\n   - ядро\n3. Соберите.")).toEqual([
      { title: "Запустите", why: "Так:\n\n    npm test" },
      { title: "Проверьте", why: "Всё зелёное.\n- окно\n- ядро" },
      { title: "Соберите", why: "" },
    ]);
  });

  it("leaves a number too long for a list in the text", () => {
    expect(stepsOf("999999999. Сверка.\n\n1000000000. Решения.")).toEqual([{ title: "Сверка", why: "1000000000. Решения." }]);
  });

  it("goes on with the steps under a subheading when the numbers go on, and keeps the subheading over them", () => {
    const parts = summaryParts(saved("### Сейчас\n\n1. Сверка.\n2. Решения.\n\n### Потом\n\nКогда решено:\n\n3. Сборка.\n4. Выпуск.\n\n### Вопросы\n\n1. Кто платит?"))!;

    expect(parts.intro).toBe("### Сейчас");
    expect(parts.steps).toEqual([
      { title: "Сверка", why: "" },
      { title: "Решения", why: "" },
      { title: "Сборка", why: "", under: "### Потом\n\nКогда решено:" },
      { title: "Выпуск", why: "" },
    ]);
    expect(parts.rest).toBe("### Вопросы\n\n1. Кто платит?");
  });

  it("takes no list of a subsection for more steps once the subsection counts anew", () => {
    const own = "### Варианты\n\n1. Картой.\n\nИли:\n\n2. Наличными.\n\n### Потом\n\n2. Сборка.";

    const parts = summaryParts(saved(`1. Сверка.\n\n${own}`))!;

    expect(parts.steps).toEqual([{ title: "Сверка", why: "" }]);
    expect(parts.rest).toBe(own);
  });

  it("takes a list started anew for more steps while no subheading stands over it", () => {
    expect(stepsOf("1. Запустите:\n\n```\nnpm test\n```\n\n1. Проверьте.")).toEqual([
      { title: "Запустите", why: "```\nnpm test\n```" },
      { title: "Проверьте", why: "" },
    ]);
  });

  it.each([
    ["spaces too few to nest it", "1. Решения.\n  - медиа\n  - хук"],
    ["a tab", "1. Решения.\n\t- медиа\n\t- хук"],
    ["blank lines before it", "1. Решения.\n\n   - медиа\n   - хук"],
  ])("moves a step's list back whole, so its points stay side by side: %s", (_, next) => {
    expect(stepsOf(next)).toEqual([{ title: "Решения", why: "- медиа\n- хук" }]);
  });

  it("keeps the steps side by side when the whole list is moved in", () => {
    expect(stepsOf("   1. Сверка.\n   2. Сборка.")).toEqual([
      { title: "Сверка", why: "" },
      { title: "Сборка", why: "" },
    ]);
  });

  it("keeps the marker of the first bullet under bold words", () => {
    expect(stepsOf("1. **Решения**\n   - медиа\n   - хук")).toEqual([{ title: "Решения", why: "- медиа\n- хук" }]);
  });

  it("has nothing to do but the text itself in an item that starts with no words", () => {
    expect(stepsOf("1. ```\n   npm test\n   ```\n\nПотом\n\n2.\n3. Сборка.")).toEqual([
      { title: null, why: "```\nnpm test\n```\n\nПотом" },
      { title: null, why: "" },
      { title: "Сборка", why: "" },
    ]);
  });

  it("puts the mismatches first of the other sections, each with the number of its points", () => {
    const parts = summaryParts(saved("1. Готово."))!;

    expect(parts.sections.map(({ heading, count }) => [heading, count])).toEqual([
      ["Что расходится", 2],
      ["Что просили", 2],
      ["Что сделано", null],
    ]);
    expect(parts.sections[0].text).toContain("в архитектуре 5%");
  });

  it("keeps what stands under deeper headings in its section and in the steps", () => {
    const text = "# Сводка\n\n## Что расходится\n\n### Скидка\n\n10% и 15%.\n\n## Что дальше\n\n### Сначала\n\n1. Согласовать скидку. Слои разные.\n";

    const parts = summaryParts(text)!;

    expect(parts.sections[0].text).toBe("### Скидка\n\n10% и 15%.");
    expect(parts.steps).toEqual([{ title: "Согласовать скидку", why: "Слои разные." }]);
  });

  it("finds no parts in a text without «Что дальше»", () => {
    expect(summaryParts("# Сводка проекта\n\nВсё сделано.\n")).toBeNull();
  });
});
