import { describe, expect, it } from "vitest";

import { editedSections, sectionsOf } from "./documentSections";

const texts = (text: string) => sectionsOf(text).map((section) => section.text);
const headings = (text: string) => sectionsOf(text).map((section) => section.heading);

describe("sectionsOf", () => {
  it("cuts at each heading # to ###, the text before the first one being a section of its own", () => {
    const text = "Вступление без заголовка.\n\n# Решение\n\nБерём Rust.\n\n## Контекст\nНужна скорость.\n### Детали\nЕщё.\n";

    expect(texts(text)).toEqual([
      "Вступление без заголовка.\n\n",
      "# Решение\n\nБерём Rust.\n\n",
      "## Контекст\nНужна скорость.\n",
      "### Детали\nЕщё.\n",
    ]);
    expect(headings(text)).toEqual([null, { level: 1, text: "Решение" }, { level: 2, text: "Контекст" }, { level: 3, text: "Детали" }]);
    expect(sectionsOf(text).map((section) => section.start)).toEqual([0, 27, 51, 79]);
  });

  it("cuts at no front matter or underlined line: only `#` headings head a section", () => {
    const text = "---\nstatus: draft\n---\n\n# Решение\n\nБерём Rust.\nПодзаголовок\n---\nЕщё.\n";

    expect(texts(text)).toEqual(["---\nstatus: draft\n---\n\n", "# Решение\n\nБерём Rust.\nПодзаголовок\n---\nЕщё.\n"]);
    expect(headings(text)).toEqual([null, { level: 1, text: "Решение" }]);
  });

  it("keeps headings #### and deeper inside the section", () => {
    expect(texts("### Шаги\n#### Первый\nа\n##### Мелкий\nб\n## Итог\nв")).toEqual(["### Шаги\n#### Первый\nа\n##### Мелкий\nб\n", "## Итог\nв"]);
  });

  it("tells headings of the same text apart by their order in the file", () => {
    const text = "## Итог\nпервый\n## Итог\nвторой\n";

    expect(texts(text)).toEqual(["## Итог\nпервый\n", "## Итог\nвторой\n"]);
    expect(headings(text)).toEqual([
      { level: 2, text: "Итог" },
      { level: 2, text: "Итог" },
    ]);
  });

  it("takes no heading inside a code block fenced by ``` or ~~~", () => {
    const text = "# Установка\n```bash\n# install\nnpm ci\n```\n~~~\n## не раздел\n~~~\n## Проверка\nnpm test\n";

    expect(texts(text)).toEqual(["# Установка\n```bash\n# install\nnpm ci\n```\n~~~\n## не раздел\n~~~\n", "## Проверка\nnpm test\n"]);
  });

  it("keeps CRLF line ends in the sections and out of the heading text", () => {
    const text = "Вступление.\r\n# Решение\r\nБерём Rust.\r\n## Итог\r\nЯдро на Rust.\r\n";

    expect(texts(text)).toEqual(["Вступление.\r\n", "# Решение\r\nБерём Rust.\r\n", "## Итог\r\nЯдро на Rust.\r\n"]);
    expect(headings(text)).toEqual([null, { level: 1, text: "Решение" }, { level: 2, text: "Итог" }]);
  });

  it("makes a file without headings one section, and an empty file none", () => {
    expect(sectionsOf("Просто текст\nбез заголовков")).toEqual([{ heading: null, text: "Просто текст\nбез заголовков", start: 0 }]);
    expect(sectionsOf("")).toEqual([]);
  });

  it.each([
    ["an introduction without a heading", "Вступление.\n\n# Решение\nтекст\n"],
    ["headings of the same text", "## Итог\nа\n## Итог\nб"],
    ["`#` inside a code block", "# Код\n```\n# не заголовок\n```\n## Дальше\n"],
    ["an unclosed code block", "# Код\n```\n## внутри\n"],
    ["CRLF line ends", "# Решение\r\n\r\nБерём Rust.\r\n## Итог\r\n"],
    ["mixed line ends and no final newline", "# А\r\nа\n## Б\nб"],
    ["blank lines only before the first heading", "\n\n# Решение\n"],
  ])("joins back byte for byte for %s", (_, text) => {
    expect(texts(text).join("")).toBe(text);
  });
});

describe("editedSections", () => {
  const DISK = "Вступление.\n# Решение\nБерём Rust.\n## Контекст\nНужна скорость.\n## Итог\nЯдро на Rust.\n";

  it("marks no section while the text is the file's own", () => {
    expect(editedSections(DISK, DISK)).toEqual([false, false, false, false]);
  });

  it("marks each section whose text was edited, in the order of the edited text", () => {
    expect(editedSections(DISK, DISK.replace("Нужна скорость.", "Нужна память."))).toEqual([false, false, true, false]);
    expect(editedSections(DISK, DISK.replace("Вступление.", "Введение.").replace("Ядро на Rust.", "Ядро на Go."))).toEqual([
      true,
      false,
      false,
      true,
    ]);
  });

  it("marks both parts of a section split in two by a heading typed into it", () => {
    const split = DISK.replace("Нужна скорость.\n", "Нужна\n## Скорость\nтеперь раздел.\n");

    expect(sectionsOf(split).map((section) => section.heading?.text)).toEqual([undefined, "Решение", "Контекст", "Скорость", "Итог"]);
    expect(editedSections(DISK, split)).toEqual([false, false, true, true, false]);
  });

  it("marks only the new part when the text before the typed heading is as it was", () => {
    const added = DISK.replace("Нужна скорость.\n", "Нужна скорость.\n## Риски\nЛимиты Gemini.\n");

    expect(editedSections(DISK, added)).toEqual([false, false, false, true, false]);
  });

  it("marks the section that took in its neighbour once a heading is no more", () => {
    const merged = DISK.replace("## Контекст\n", "Контекст:\n");

    expect(editedSections(DISK, merged)).toEqual([false, true, false]);
  });

  it("leaves sections of the same text unmarked when another one is edited", () => {
    const twins = "## Итог\nа\n## Итог\nа\n## Итог\nа\n";

    expect(editedSections(twins, "## Итог\nа\n## Итог\nб\n## Итог\nа\n")).toEqual([false, true, false]);
  });
});
