import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { mockIPC } from "@tauri-apps/api/mocks";
import { describe, expect, it, vi } from "vitest";

import type { DocumentView, FileLink, FileProblem, FileProblems } from "./api";
import { DocumentModal } from "./DocumentModal";

const ROOT = "D:\\cafe";
const CODE = "src/discount.ts";
const CODE_TEXT = "// Discount.\n\nconst REGULAR_AFTER = 3;\nconst DISCOUNT = 0.15;\nf(1;\n";
const CLIENT = "docs/client/features/F-002.md";
const CLIENT_TEXT = [
  "# Скидка",
  "",
  "- **Источник:** [письмо](../originals/letter.md)",
  "",
  "| ID | Требование |",
  "|---|---|",
  "| **REQ-005** | Скидка **10%** на весь заказ |",
  "",
  "```",
  "[пример](missing.md)",
  "```",
  "",
].join("\n");

const viewOf = (path: string, text: string, extra: Partial<DocumentView> = {}): DocumentView => ({
  path,
  kind: "code",
  page: null,
  before: text,
  marked: null,
  after: "",
  ...extra,
});

/** Where `quote` stands in `text`, as the app tells a spot. */
function spotOf(text: string, quote: string, page: number | null = null): FileProblem["spots"][number] {
  const from = text.indexOf(quote);
  if (from < 0) throw new Error(`no «${quote}» in the file`);
  return { page, line: text.slice(0, from).split("\n").length, from, to: from + quote.length };
}

const mismatch = (text: string, quote: string, extra: Partial<FileProblem> = {}): FileProblem => ({
  source: "analysis",
  severity: "error",
  title: "Слои говорят разное",
  text: "В заявке скидка 10%, а в коде 15%.",
  spots: [spotOf(text, quote)],
  sides: [
    { layer: "code", path: CODE, page: null, line: 4, quote: "const DISCOUNT = 0.15", found: true },
    { layer: "client", path: CLIENT, page: null, line: 7, quote: "Скидка 10% на весь заказ", found: true },
  ],
  missing: null,
  ...extra,
});

const missing = (text: string, quote: string): FileProblem => ({
  source: "syntax",
  severity: "error",
  title: "Ожидалось «)»",
  text: "После подчёркнутого не хватает «)».",
  spots: [spotOf(text, quote)],
  sides: [],
  missing: ")",
});

const changed: FileProblem = {
  source: "analysis",
  severity: "warning",
  title: "Место изменилось после сверки",
  text: "Было: «старый текст». Запустите сверку заново.",
  spots: [],
  sides: [],
  missing: null,
};

const found = (text: string, problems: FileProblem[], notes: FileProblems["notes"] = []): FileProblems => ({
  text,
  problems,
  notes,
});

/** Opens `view` as a file of the project whose problems the app answers with `answer`. */
function open(view: DocumentView, answer: () => FileProblems | Promise<FileProblems>) {
  const calls: { path: string; page: number | null; links: FileLink[] }[] = [];
  mockIPC((cmd, args) => {
    if (cmd !== "file_problems") throw new Error(`unexpected command ${cmd}`);
    calls.push(args as (typeof calls)[number]);
    return answer();
  });
  const onClose = vi.fn();
  render(<DocumentModal opened={{ state: "shown", view, cited: null, root: ROOT }} onClose={onClose} />);
  const dialog = screen.getByRole("dialog");
  return { calls, onClose, dialog, panel: () => within(dialog).getByRole("region", { name: "Проблемы" }) };
}

const place = (dialog: HTMLElement, name: string | RegExp) => within(dialog).findByRole("button", { name });
const card = (dialog: HTMLElement, name: string) => within(dialog).queryByRole("group", { name });

describe("DocumentModal — problems in the file", () => {
  it("opens the card of an underlined place by a click, with both sides quoted, and folds it by another", async () => {
    const { dialog } = open(viewOf(CODE, CODE_TEXT), () => found(CODE_TEXT, [mismatch(CODE_TEXT, "const DISCOUNT = 0.15")]));
    const spot = await place(dialog, "Слои говорят разное: «const DISCOUNT = 0.15»");
    expect(spot).toHaveAttribute("aria-expanded", "false");
    expect(card(dialog, "Слои говорят разное")).toBeNull();

    fireEvent.click(spot);

    expect(spot).toHaveAttribute("aria-expanded", "true");
    const shown = card(dialog, "Слои говорят разное")!;
    expect(shown).toHaveTextContent("В заявке скидка 10%, а в коде 15%.");
    expect(shown).not.toHaveTextContent("сверка");
    expect(shown).toHaveTextContent("const DISCOUNT = 0.15");
    expect(shown).toHaveTextContent("≠");
    expect(shown).toHaveTextContent("Скидка 10% на весь заказ");
    expect(within(shown).getByRole("region", { name: "код" })).toHaveTextContent(/discount\.ts\s*4\s*const DISCOUNT = 0\.15/);
    expect(within(shown).getByRole("region", { name: "документация заказчика" })).toHaveTextContent(/F-002\.md\s*7\s*Скидка 10%/);
    expect(shown.previousElementSibling).toHaveAttribute("data-line", "4");

    fireEvent.click(spot);
    expect(card(dialog, "Слои говорят разное")).toBeNull();
  });

  it("shows the same card on hover over the text, keeps it while the pointer is on it and pins it by a click", async () => {
    const { dialog } = open(viewOf(CODE, CODE_TEXT), () => found(CODE_TEXT, [mismatch(CODE_TEXT, "const DISCOUNT = 0.15")]));
    const user = userEvent.setup();
    const spot = await place(dialog, /const DISCOUNT/);

    await user.hover(spot);
    const floating = card(dialog, "Слои говорят разное")!;
    expect(floating).toHaveTextContent("Скидка 10% на весь заказ");
    expect(spot).toHaveAttribute("aria-expanded", "false");

    await user.hover(floating);
    await act(() => new Promise((resolve) => setTimeout(resolve, 300)));
    expect(card(dialog, "Слои говорят разное")).not.toBeNull();

    await user.unhover(floating);
    await waitFor(() => expect(card(dialog, "Слои говорят разное")).toBeNull());

    await user.hover(spot);
    await user.click(card(dialog, "Слои говорят разное")!);
    expect(spot).toHaveAttribute("aria-expanded", "true");
    expect(within(dialog).getAllByRole("group", { name: "Слои говорят разное" })).toHaveLength(1);
  });

  it("folds the cards by Escape first and closes the window by the next one; the keyboard opens a card", async () => {
    const { dialog, onClose } = open(viewOf(CODE, CODE_TEXT), () => found(CODE_TEXT, [missing(CODE_TEXT, "f(1")]));
    const spot = await place(dialog, "Ожидалось «)»: «f(1»");

    fireEvent.keyDown(spot, { key: "Enter" });
    expect(card(dialog, "Ожидалось «)»")).toHaveTextContent("Не хватает )");
    fireEvent.keyDown(document, { key: "Escape" });
    expect(card(dialog, "Ожидалось «)»")).toBeNull();
    expect(onClose).not.toHaveBeenCalled();
    fireEvent.keyDown(document, { key: "Escape" });
    expect(onClose).toHaveBeenCalledOnce();
  });

  it("folds a card by its own button", async () => {
    const { dialog } = open(viewOf(CODE, CODE_TEXT), () => found(CODE_TEXT, [missing(CODE_TEXT, "f(1")]));
    fireEvent.click(await place(dialog, /f\(1/));

    fireEvent.click(within(card(dialog, "Ожидалось «)»")!).getByRole("button", { name: "Свернуть пояснение" }));

    expect(card(dialog, "Ожидалось «)»")).toBeNull();
  });

  it("hides a floating card by its own button, without opening it in the text", async () => {
    const { dialog } = open(viewOf(CODE, CODE_TEXT), () => found(CODE_TEXT, [missing(CODE_TEXT, "f(1")]));
    const spot = await place(dialog, /f\(1/);
    fireEvent.mouseOver(spot);

    fireEvent.click(within(card(dialog, "Ожидалось «)»")!).getByRole("button", { name: "Свернуть пояснение" }));

    expect(card(dialog, "Ожидалось «)»")).toBeNull();
    expect(spot).toHaveAttribute("aria-expanded", "false");
  });

  it("underlines a picture that is not there, one without a caption too", async () => {
    const text = "![схема](img/a.png)\n\nТекст.\n\n[![](img/b.png)](b.md)\n";
    const dead = (quote: string): FileProblem => ({
      ...changed,
      source: "link",
      title: "Ссылка ведёт в никуда",
      spots: [spotOf(text, quote)],
    });
    const { dialog } = open(viewOf("docs/a.md", text, { kind: "docs" }), () =>
      found(text, [dead("![схема](img/a.png)"), dead("[![](img/b.png)](b.md)")]),
    );

    expect(await place(dialog, "Ссылка ведёт в никуда: «[схема]»")).toBeInTheDocument();
    fireEvent.click(await place(dialog, "Ссылка ведёт в никуда: «[картинка]»"));
    expect(card(dialog, "Ссылка ведёт в никуда")).not.toBeNull();
  });

  it("tells every mismatch of one place on one card, the place itself quoted once", async () => {
    const quote = "const DISCOUNT = 0.15";
    const spec = { layer: "tech_docs" as const, path: "docs/specs/orders.md", page: null, line: 9, quote: "скидка 12%", found: true };
    const other = mismatch(CODE_TEXT, quote, { text: "В спеке скидка 12%.", sides: [mismatch(CODE_TEXT, quote).sides[0], spec] });
    const { dialog } = open(viewOf(CODE, CODE_TEXT), () => found(CODE_TEXT, [mismatch(CODE_TEXT, quote), other]));

    fireEvent.click(await place(dialog, "Слои говорят разное: «const DISCOUNT = 0.15»"));

    const cards = within(dialog).getAllByRole("group", { name: "Слои говорят разное" });
    expect(cards).toHaveLength(1);
    expect(cards[0]).toHaveTextContent("2 расхождения");
    expect(cards[0].textContent!.split(quote)).toHaveLength(2);
    const [first, second] = within(cards[0]).getAllByRole("listitem");
    expect(first).toHaveTextContent(/≠.*Скидка 10% на весь заказ.*В заявке скидка 10%, а в коде 15%\./);
    expect(second).toHaveTextContent(/≠.*техническая документация.*скидка 12%.*В спеке скидка 12%\./);
    expect(first).toHaveAttribute("aria-current", "true");
    expect(second).not.toHaveAttribute("aria-current");

    fireEvent.click(within(dialog).getByRole("button", { name: "Следующая проблема" }));
    expect(second).toHaveAttribute("aria-current", "true");
    expect(first).not.toHaveAttribute("aria-current");
  });

  it("names the kind of each mismatch of one place when the kinds differ, and what has nothing against it", async () => {
    const quote = "const DISCOUNT = 0.15";
    const alone = mismatch(CODE_TEXT, quote, { title: "Реализация без требования", text: "Скидку никто не просил.", sides: [mismatch(CODE_TEXT, quote).sides[0]] });
    const { dialog } = open(viewOf(CODE, CODE_TEXT), () => found(CODE_TEXT, [mismatch(CODE_TEXT, quote), alone]));

    fireEvent.click(await place(dialog, /const DISCOUNT/));

    const [first, second] = within(card(dialog, "Несоответствия")!).getAllByRole("listitem");
    expect(first).toHaveTextContent("Слои говорят разное");
    expect(second).toHaveTextContent("Реализация без требования");
    expect(second).toHaveTextContent("Скидку никто не просил.");
    expect(second).not.toHaveTextContent("≠");
  });

  it("keeps an error of another kind on the same line on a card of its own", async () => {
    const quote = "const DISCOUNT = 0.15";
    const { dialog } = open(viewOf(CODE, CODE_TEXT), () => found(CODE_TEXT, [mismatch(CODE_TEXT, quote), missing(CODE_TEXT, "0.15")]));

    fireEvent.click(await place(dialog, /«0\.15»/));

    expect(card(dialog, "Слои говорят разное")).not.toBeNull();
    expect(card(dialog, "Ожидалось «)»")).not.toBeNull();
  });

  it("names a layer and a file once for all their lines, the place the card is under lit", async () => {
    const quote = "const DISCOUNT = 0.15";
    const [code, client] = mismatch(CODE_TEXT, quote).sides;
    const sibling = { ...code, line: 3, quote: "const REGULAR_AFTER = 3" };
    const both = mismatch(CODE_TEXT, quote, { spots: [spotOf(CODE_TEXT, "const REGULAR_AFTER = 3"), spotOf(CODE_TEXT, quote)], sides: [code, sibling, client] });
    const { dialog } = open(viewOf(CODE, CODE_TEXT), () => found(CODE_TEXT, [both]));

    fireEvent.click(await place(dialog, /const DISCOUNT/));

    const shown = card(dialog, "Слои говорят разное")!;
    const own = within(shown).getByRole("region", { name: "код" });
    expect(own).toHaveTextContent(/^код\s*discount\.ts\s*3\s*const REGULAR_AFTER = 3\s*4\s*const DISCOUNT = 0\.15$/);
    expect(own.querySelector("[aria-current]")).toHaveTextContent("const DISCOUNT = 0.15");
    expect(within(shown).getAllByRole("region")).toHaveLength(2);
    expect(shown.previousElementSibling).toHaveAttribute("data-line", "4");
  });

  it("sets nothing against a place when every other one is of its layer", async () => {
    const quote = "const DISCOUNT = 0.15";
    const [code] = mismatch(CODE_TEXT, quote).sides;
    const { dialog } = open(viewOf(CODE, CODE_TEXT), () =>
      found(CODE_TEXT, [mismatch(CODE_TEXT, quote, { sides: [code, { ...code, line: 3, quote: "const REGULAR_AFTER = 3" }] })]),
    );

    fireEvent.click(await place(dialog, /const DISCOUNT/));

    const shown = card(dialog, "Слои говорят разное")!;
    expect(shown).not.toHaveTextContent("≠");
    expect(shown).toHaveTextContent("const REGULAR_AFTER = 3");
  });

  it("shows one card over overlapping quotes of one line, its kind named once", async () => {
    const { dialog } = open(viewOf(CODE, CODE_TEXT), () =>
      found(CODE_TEXT, [mismatch(CODE_TEXT, "const DISCOUNT = 0.15"), mismatch(CODE_TEXT, "DISCOUNT = 0.15")]),
    );
    fireEvent.mouseOver(await place(dialog, "Слои говорят разное: «const DISCOUNT = 0.15»"));

    expect(within(dialog).getAllByRole("group", { name: "Слои говорят разное" })).toHaveLength(1);
  });

  it("keeps the other lines of a mismatch on the card it shares, its layer and file still named once", async () => {
    const quote = "const DISCOUNT = 0.15";
    const [code, client] = mismatch(CODE_TEXT, quote).sides;
    const sibling = { ...code, line: 3, quote: "const REGULAR_AFTER = 3" };
    const both = mismatch(CODE_TEXT, quote, { spots: [spotOf(CODE_TEXT, "const REGULAR_AFTER = 3"), spotOf(CODE_TEXT, quote)], sides: [sibling, code, client] });
    const { dialog } = open(viewOf(CODE, CODE_TEXT), () => found(CODE_TEXT, [both, mismatch(CODE_TEXT, quote, { text: "Иначе." })]));

    fireEvent.click(await place(dialog, /«const DISCOUNT/));

    const shown = card(dialog, "Слои говорят разное")!;
    const own = within(shown).getByRole("region", { name: "код" });
    expect(own).toHaveTextContent(/^код\s*discount\.ts\s*3\s*const REGULAR_AFTER = 3\s*4\s*const DISCOUNT = 0\.15$/);
    expect(own.querySelectorAll("[aria-current]")).toHaveLength(1);
    expect(shown.textContent!.split("discount.ts")).toHaveLength(2);
  });

  it("does not light a quote that is gone, though its old line is the one the card is under", async () => {
    const quote = "const DISCOUNT = 0.15";
    const [code, client] = mismatch(CODE_TEXT, quote).sides;
    const gone = { ...code, quote: "const GONE = 1", found: false };
    const { dialog } = open(viewOf(CODE, CODE_TEXT), () => found(CODE_TEXT, [mismatch(CODE_TEXT, quote, { sides: [gone, code, client] })]));

    fireEvent.click(await place(dialog, /const DISCOUNT/));

    const lit = card(dialog, "Слои говорят разное")!.querySelectorAll("[aria-current]");
    expect(Array.from(lit, (line) => line.textContent)).toEqual([expect.stringContaining(quote)]);
  });

  it("gives a third layer a block of its own", async () => {
    const quote = "const DISCOUNT = 0.15";
    const base = mismatch(CODE_TEXT, quote);
    const third = { layer: "tech_docs" as const, path: "docs/specs/orders.md", page: null, line: 9, quote: "скидка 12%", found: true };
    const { dialog } = open(viewOf(CODE, CODE_TEXT), () => found(CODE_TEXT, [{ ...base, sides: [...base.sides, third] }]));

    fireEvent.click(await place(dialog, /const DISCOUNT/));

    const shown = card(dialog, "Слои говорят разное")!;
    expect(within(shown).getAllByRole("region").map((block) => block.getAttribute("aria-label"))).toEqual([
      "код",
      "документация заказчика",
      "техническая документация",
    ]);
    expect(within(shown).getByRole("region", { name: "техническая документация" })).toHaveTextContent(/orders\.md\s*9\s*скидка 12%/);
  });

  it("keeps the footnote's quote marked around a problem inside it", async () => {
    const at = CODE_TEXT.indexOf("const DISCOUNT");
    const view = viewOf(CODE, CODE_TEXT, { before: CODE_TEXT.slice(0, at), marked: "const DISCOUNT = 0.15;", after: CODE_TEXT.slice(at + 22) });
    const { dialog } = open(view, () => found(CODE_TEXT, [mismatch(CODE_TEXT, "0.15")]));

    const spot = await place(dialog, "Слои говорят разное: «0.15»");

    expect(spot.closest("mark")).not.toBeNull();
    const marked = Array.from(dialog.querySelectorAll("mark"), (mark) => mark.textContent).join("");
    expect(marked).toBe("const DISCOUNT = 0.15;");
  });

  it("underlines a place of a laid-out Markdown file and opens its card in the same cell, without switching the view", async () => {
    const { dialog, panel } = open(viewOf(CLIENT, CLIENT_TEXT, { kind: "client" }), () =>
      found(CLIENT_TEXT, [mismatch(CLIENT_TEXT, "Скидка **10%** на весь заказ")]),
    );
    await waitFor(() => expect(dialog.querySelector(".problem")).not.toBeNull());
    expect(Array.from(dialog.querySelectorAll(".problem"), (piece) => piece.textContent).join("")).toBe("Скидка 10% на весь заказ");
    expect(dialog.querySelectorAll(".problem[tabindex='0']")).toHaveLength(1);

    fireEvent.click(within(panel()).getByRole("button", { name: /В заявке скидка/ }));

    expect(card(dialog, "Слои говорят разное")!.closest("td")).toHaveTextContent("Скидка 10% на весь заказ");
    expect(within(dialog).getByRole("radio", { name: "Оформлено" })).toHaveAttribute("aria-checked", "true");
  });

  it("asks about the links of a Markdown file with where they stand, those in a code block left out", async () => {
    const { calls } = open(viewOf(CLIENT, CLIENT_TEXT, { kind: "client" }), () => found(CLIENT_TEXT, []));

    await waitFor(() => expect(calls).toHaveLength(1));
    const link = "[письмо](../originals/letter.md)";
    const from = CLIENT_TEXT.indexOf(link);
    expect(calls[0].links).toEqual([{ address: "../originals/letter.md", from, to: from + link.length }]);
    expect(calls[0].path).toBe(CLIENT);
  });

  it("underlines a place on a page of a PDF", async () => {
    const text = "Вторая страница.\n\nОтчёт пишется на\nрусском.";
    const quote = "Отчёт пишется на\nрусском";
    const problem = { ...mismatch(text, quote), spots: [spotOf(text, quote, 2)] };
    const { dialog, calls, panel } = open(viewOf("docs/brief.pdf", text, { page: 2, kind: "client" }), () => found(text, [problem]));

    const spot = await place(dialog, /Слои говорят разное: «Отчёт/);
    fireEvent.click(spot);

    expect(card(dialog, "Слои говорят разное")).not.toBeNull();
    expect(calls[0].page).toBe(2);
    expect(panel()).toHaveTextContent("стр. 2");
  });
});

describe("DocumentModal — the line and the list of problems", () => {
  const all = () => [mismatch(CODE_TEXT, "const DISCOUNT = 0.15"), missing(CODE_TEXT, "f(1"), changed];
  const twice = () => ({
    ...mismatch(CODE_TEXT, "const DISCOUNT = 0.15"),
    spots: [spotOf(CODE_TEXT, "const REGULAR_AFTER = 3"), spotOf(CODE_TEXT, "const DISCOUNT = 0.15")],
  });
  const listButton = (dialog: HTMLElement) => within(dialog).findByRole("button", { name: /^Проблемы: / });
  const list = (dialog: HTMLElement) => within(dialog).queryByRole("group", { name: "Список проблем" });
  const rows = (dialog: HTMLElement) => within(list(dialog)!).getAllByRole("listitem").map((row) => row.textContent);
  const next = (dialog: HTMLElement) => fireEvent.click(within(dialog).getByRole("button", { name: "Следующая проблема" }));

  it("shows the file at once and tells that the problems are looked for", async () => {
    let answer: (value: FileProblems) => void = () => {};
    const { dialog, panel } = open(viewOf(CODE, CODE_TEXT), () => new Promise<FileProblems>((resolve) => (answer = resolve)));

    expect(dialog).toHaveTextContent("const DISCOUNT = 0.15;");
    expect(panel()).toHaveTextContent("Ищу проблемы…");

    await waitFor(() => expect(answer).not.toHaveLength(0));
    await act(async () => answer(found(CODE_TEXT, [])));
    expect(panel()).toHaveTextContent("Проблем не найдено");
    expect(panel()).not.toHaveTextContent("Ищу проблемы…");
    expect(within(dialog).queryByRole("button", { name: /^Проблемы/ })).toBeNull();
  });

  it("tells one problem under the file, the first until another is chosen, and a mismatch of two lines once", async () => {
    const { dialog, panel } = open(viewOf(CODE, CODE_TEXT), () => found(CODE_TEXT, [twice(), missing(CODE_TEXT, "f(1"), changed]));
    expect(await listButton(dialog)).toHaveTextContent("Проблемы: 3");
    expect(panel()).toHaveTextContent(/В заявке скидка 10%, а в коде 15%\..*строки 3, 4 · 1 из 3/);
    expect(within(panel()).queryByRole("listitem")).toBeNull();

    next(dialog);
    next(dialog);
    expect(panel()).toHaveTextContent(/Место изменилось после сверки\. Было.*без строки · 2 из 3/);
    next(dialog);
    expect(panel()).toHaveTextContent(/Ожидалось «\)»\. После подчёркнутого не хватает «\)»\..*строка 5 · 3 из 3/);
  });

  it("opens the list by the button in the header, leads to the chosen problem and folds the list", async () => {
    const { dialog, onClose } = open(viewOf(CODE, CODE_TEXT), () => found(CODE_TEXT, all()));
    const button = await listButton(dialog);
    expect(list(dialog)).toBeNull();

    fireEvent.click(button);
    expect(button).toHaveAttribute("aria-expanded", "true");
    expect(rows(dialog)).toEqual([
      expect.stringMatching(/В заявке скидка 10%.*строка 4/),
      expect.stringMatching(/Место изменилось после сверки.*без строки/),
      expect.stringMatching(/Ожидалось «\)».*строка 5/),
    ]);

    fireEvent.click(within(list(dialog)!).getByRole("button", { name: /Ожидалось «\)»/ }));
    expect(list(dialog)).toBeNull();
    expect(card(dialog, "Ожидалось «)»")).not.toBeNull();

    fireEvent.click(button);
    fireEvent.keyDown(document, { key: "Escape" });
    expect(list(dialog)).toBeNull();
    expect(card(dialog, "Ожидалось «)»")).not.toBeNull();
    fireEvent.click(button);
    fireEvent.mouseDown(dialog.querySelector(".modal-text")!);
    expect(list(dialog)).toBeNull();
    expect(onClose).not.toHaveBeenCalled();
  });

  it("narrows the list, and the underlines with it, by source", async () => {
    const { dialog } = open(viewOf(CODE, CODE_TEXT), () => found(CODE_TEXT, all()));
    fireEvent.click(await listButton(dialog));
    const shown = within(list(dialog)!);
    expect(shown.getByRole("button", { name: "Все 3" })).toHaveAttribute("aria-pressed", "true");
    expect(shown.getByRole("button", { name: "Сверка 2" })).toBeInTheDocument();
    expect(shown.queryByRole("button", { name: /^Ссылки/ })).toBeNull();

    fireEvent.click(shown.getByRole("button", { name: "Синтаксис 1" }));

    expect(rows(dialog)).toHaveLength(1);
    expect(within(dialog).queryByRole("button", { name: /«const DISCOUNT/ })).toBeNull();
    expect(within(dialog).getByRole("button", { name: /«f\(1»/ })).toBeInTheDocument();
  });

  it("has no filter when all the problems are of one source", async () => {
    const { dialog } = open(viewOf(CODE, CODE_TEXT), () => found(CODE_TEXT, [twice(), changed]));

    fireEvent.click(await listButton(dialog));

    expect(within(list(dialog)!).queryByRole("button", { name: /^(Все|Сверка|Синтаксис) \d/ })).toBeNull();
    expect(within(list(dialog)!).getByRole("heading", { name: "Сверка" })).toBeInTheDocument();
  });

  it("leads to a problem's place and opens its card alone, by the line and by the arrows", async () => {
    const scrolled: Element[] = [];
    Element.prototype.scrollIntoView = function () {
      scrolled.push(this);
    };
    const { dialog, panel } = open(viewOf(CODE, CODE_TEXT), () => found(CODE_TEXT, all()));
    const first = await place(dialog, /«const DISCOUNT/);

    fireEvent.click(within(panel()).getByRole("button", { name: /В заявке скидка/ }));
    expect(card(dialog, "Слои говорят разное")).not.toBeNull();
    expect(scrolled).toContain(first);

    next(dialog);
    expect(card(dialog, "Слои говорят разное")).toBeNull();
    next(dialog);
    expect(card(dialog, "Ожидалось «)»")).not.toBeNull();

    next(dialog);
    expect(card(dialog, "Слои говорят разное")).not.toBeNull();
    fireEvent.click(within(dialog).getByRole("button", { name: "Предыдущая проблема" }));
    expect(card(dialog, "Ожидалось «)»")).not.toBeNull();
    Reflect.deleteProperty(Element.prototype, "scrollIntoView");
  });

  it("sets the place it stands at apart from the other places of the same mismatch, in the text and beside the scroll bar", async () => {
    const { dialog } = open(viewOf(CODE, CODE_TEXT), () => found(CODE_TEXT, [twice(), missing(CODE_TEXT, "f(1")]));
    const above = await place(dialog, /«const REGULAR_AFTER/);
    const below = await place(dialog, /«const DISCOUNT/);
    const ticks = within(within(dialog).getByRole("navigation", { name: "Места проблем" })).getAllByRole("button");
    expect(ticks.map((tick) => tick.getAttribute("aria-label"))).toEqual(["Строка 3", "Строка 4", "Строка 5"]);
    expect(dialog.querySelector("[aria-current]")).toBeNull();

    next(dialog);
    expect(above).toHaveAttribute("aria-current", "true");
    expect(below).not.toHaveAttribute("aria-current");
    expect(below).toHaveClass("problem--kin");
    expect(ticks[0]).toHaveAttribute("aria-current", "true");

    fireEvent.click(ticks[1]);
    expect(below).toHaveAttribute("aria-current", "true");
    expect(above).not.toHaveAttribute("aria-current");
    expect(above).toHaveClass("problem--kin");
    expect(card(dialog, "Слои говорят разное")!.previousElementSibling).toHaveAttribute("data-line", "4");

    next(dialog);
    expect(below).not.toHaveAttribute("aria-current");
    expect(below).not.toHaveClass("problem--kin");
    expect(ticks[2]).toHaveAttribute("aria-current", "true");
  });

  it("underlines nothing when the file has changed since it was opened", async () => {
    const { dialog, panel } = open(viewOf(CODE, CODE_TEXT), () => found(`// new\n${CODE_TEXT}`, all()));

    await waitFor(() => expect(panel()).toHaveTextContent("Файл изменился — откройте его заново"));
    expect(dialog.querySelector(".problem")).toBeNull();
  });

  it("tells why some problems are not shown, and leaves the file open when none could be looked for", async () => {
    const reason = "Отчёт docs/mismatches/a.json не прочитан: пусто";
    const partly = open(viewOf(CODE, CODE_TEXT), () =>
      found(CODE_TEXT, [], [{ kind: "too_large" }, { kind: "script_only" }, { kind: "report_unreadable", reason }]),
    );
    await waitFor(() => expect(partly.panel()).toHaveTextContent(reason));
    expect(partly.panel()).toHaveTextContent("Файл слишком большой: синтаксис не проверялся");
    expect(partly.panel()).toHaveTextContent("Шаблон не проверяется — только код внутри <script>");
  });

  it("tells a failed check under the file, the file still shown", async () => {
    const { dialog, panel } = open(viewOf(CODE, CODE_TEXT), () => Promise.reject({ message: "Папка проекта не найдена" }));

    await waitFor(() => expect(panel()).toHaveTextContent("Проблемы не проверены: Папка проекта не найдена"));
    expect(dialog).toHaveTextContent("const DISCOUNT = 0.15;");
  });

  it("has no line of problems for what is no file of the project, such as the mismatch report", () => {
    render(<DocumentModal opened={{ state: "shown", view: viewOf("docs/mismatches/a.md", "# Отчёт", { kind: "report" }), cited: null }} onClose={() => {}} />);

    expect(screen.queryByRole("region", { name: "Проблемы" })).toBeNull();
  });
});
