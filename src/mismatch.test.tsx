import { render } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import type { MismatchItem } from "./api";
import { mismatchText, Told } from "./mismatch";

const item = (text: string, kind: MismatchItem["kind"] = "contradiction"): MismatchItem => ({ number: 1, kind, text, places: [] });

describe("mismatchText", () => {
  it.each([
    ["**Слои говорят разное:** скидка иная [1].", "Скидка иная."],
    ["### Слои говорят разное\nСкидка иная.", "Скидка иная."],
    ["Слои говорят разное — «скидка» иная.", "«скидка» иная."],
    ["Скидка в коде иная.", "Скидка в коде иная."],
  ])("leaves the kind and the footnotes out of %j", (text, told) => {
    expect(mismatchText(item(text))).toBe(told);
  });

  it("keeps the indexes of quoted code", () => {
    const text = "Код берёт `items[0]`, а спека — последний [2].\n```\na[1]\n```";

    expect(mismatchText(item(text))).toBe("Код берёт `items[0]`, а спека — последний.\n```\na[1]\n```");
  });
});

describe("Told", () => {
  it("lays out bold and code and drops heading marks", () => {
    const { container } = render(<Told text={"## Итог\n**10%** в `a[0]`"} />);

    expect(container.innerHTML).toBe("Итог\n<strong>10%</strong> в <code>a[0]</code>");
  });
});
