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
