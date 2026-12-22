import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it } from "vitest";

import type { ComparedFile, MismatchItem, PairReport, Place, PlaceNow, ReportComparison } from "./api";
import { ReportDiffView } from "./ReportDiffView";
import { mockWindow } from "./test-backend";

const ROOT = "D:\\LivingDocs";
const REPORT = "docs/mismatches/2026-12-12-1200.md";
const CLIENT = "docs/client/a.md";
const SPEC = "docs/specs/b.md";
const CODE = "src/report.rs";

const CLIENT_QUOTE = "Отчёт пишется на русском";
const SPEC_QUOTE = "Отчёт пишется на английском";
const CODE_QUOTE = "fn write_report";

/** Twelve lines, the sixth holding the client's requirement. */
const CLIENT_TEXT = Array.from({ length: 12 }, (_, at) => (at === 5 ? `- **REQ-001** ${CLIENT_QUOTE}.` : `строка ${at + 1}`)).join("\n");
const SPEC_TEXT = `# Отчёт\n${SPEC_QUOTE}.\nКонец.`;
const CODE_TEXT = `use std::fs;\n\n${CODE_QUOTE}() {}\n`;

const place = (layer: Place["layer"], path: string, line: number, cited: string): Place => ({
  layer,
  package: layer === "client" ? "Документация заказчика" : layer === "code" ? "Код: src" : "Спеки и тикеты",
  path,
  line_from: line,
  line_to: line,
  cited_text: cited,
  footnotes: [1],
});

function found(files: ComparedFile[], file: number, line: number, cited: string): Extract<PlaceNow, { state: "found" }> {
  const from = files[file].text.indexOf(cited);
  return { state: "found", file, line_from: line, line_to: line, mark_from: from, mark_to: from + cited.length, moved_from: null };
}

const FILES: ComparedFile[] = [
  { path: CLIENT, page: null, text: CLIENT_TEXT },
  { path: SPEC, page: null, text: SPEC_TEXT },
  { path: CODE, page: null, text: CODE_TEXT },
];

const ITEMS: MismatchItem[] = [
  {
    number: 1,
    kind: "contradiction",
    text: "Язык отчёта расходится: заказчик просит русский, спека — английский.",
    places: [place("client", CLIENT, 6, CLIENT_QUOTE), place("tech_docs", SPEC, 2, SPEC_QUOTE)],
  },
  {
    number: 2,
    kind: "unrequested",
    text: "Спека описывает английский отчёт, которого заказчик не просил.",
    places: [place("tech_docs", SPEC, 2, SPEC_QUOTE)],
  },
];

const PAIRS: PairReport[] = [
  { left: "client", right: "tech_docs", state: "checked", items: ITEMS },
  {
    left: "tech_docs",
    right: "code",
    state: "checked",
    items: [{ number: 1, kind: "unimplemented", text: "Код пишет отчёт без языка.", places: [place("code", CODE, 3, CODE_QUOTE)] }],
  },
];

const COMPARISON: ReportComparison = {
  path: REPORT,
  report: { started_at: "2026-12-12T12:00:00+02:00", commit: "abc1234def5678", pairs: PAIRS },
  files: FILES,
  places_now: [
    [[found(FILES, 0, 6, CLIENT_QUOTE), found(FILES, 1, 2, SPEC_QUOTE)], [found(FILES, 1, 2, SPEC_QUOTE)]],
    [[found(FILES, 2, 3, CODE_QUOTE)]],
  ],
};

function renderView(comparison: ReportComparison = COMPARISON, props: Partial<Parameters<typeof ReportDiffView>[0]> = {}) {
  mockWindow({ compare_report: () => comparison });
  return render(
    <ReportDiffView root={ROOT} path={REPORT} when="сегодня 12:00" onClose={() => {}} onDiscuss={() => {}} onFailed={() => {}} {...props} />,
  );
}

beforeEach(() => {
  localStorage.clear();
});

describe("ReportDiffView", () => {
  it("shows the report whole-window with its findings listed and the first compared side by side (С1, С2)", async () => {
    renderView();

    const view = await screen.findByRole("dialog", { name: "Сверка" });
    expect(within(view).getByText("Сверка · сегодня 12:00 · коммит abc1234 · 3 находки")).toBeInTheDocument();
    expect(within(view).getByText("Находка 1 из 3")).toBeInTheDocument();

    const findings = within(within(view).getByRole("list", { name: "Находки" })).getAllByRole("listitem");
    expect(findings).toHaveLength(3);
    expect(findings[0]).toHaveTextContent(`${CLIENT} ↔ ${SPEC}`);

    const finding = within(view).getByRole("article", { name: "Находка 1" });
    expect(within(finding).getByText(/Язык отчёта расходится/)).toBeInTheDocument();

    const client = within(finding).getByRole("region", { name: "документация заказчика" });
    expect(within(client).getByText("a.md")).toHaveAttribute("title", CLIENT);
    expect(within(client).getByText(CLIENT_QUOTE, { selector: "mark" })).toBeInTheDocument();
    expect(within(client).getByText("строка 4")).toBeInTheDocument();
    expect(within(client).getByText("строка 8")).toBeInTheDocument();
    expect(within(client).queryByText("строка 3")).not.toBeInTheDocument();
    expect(within(client).queryByText("строка 9")).not.toBeInTheDocument();

    await userEvent.click(within(client).getByRole("button", { name: "⋯ 3 строки без расхождений — развернуть" }));
    expect(within(client).getByText("строка 1")).toBeInTheDocument();
    expect(within(client).getByRole("button", { name: "⋯ 4 строки без расхождений — развернуть" })).toBeInTheDocument();

    const spec = within(finding).getByRole("region", { name: "техническая документация" });
    expect(within(spec).getByText("b.md")).toBeInTheDocument();
    expect(within(finding).getByRole("group", { name: "Слои говорят разное" })).toHaveTextContent("≠");
    expect(within(spec).getByText(SPEC_QUOTE, { selector: "mark" })).toBeInTheDocument();
  });

  it("steps between findings by ↑/↓, F7/Shift+F7 and the list, and stops at both ends (С3, С3а)", async () => {
    renderView();
    const view = await screen.findByRole("dialog", { name: "Сверка" });
    const next = within(view).getByRole("button", { name: "Следующая находка (F7)" });
    const previous = within(view).getByRole("button", { name: "Предыдущая находка (Shift+F7)" });
    expect(previous).toBeDisabled();

    await userEvent.keyboard("{F7}");
    expect(within(view).getByText("Находка 2 из 3")).toBeInTheDocument();
    expect(within(view).getByRole("article", { name: "Находка 2" })).toHaveTextContent("Спека описывает английский отчёт");

    await userEvent.click(next);
    expect(within(view).getByText("Находка 3 из 3")).toBeInTheDocument();
    expect(next).toBeDisabled();
    await userEvent.keyboard("{F7}");
    expect(within(view).getByText("Находка 3 из 3")).toBeInTheDocument();

    await userEvent.keyboard("{Shift>}{F7}{/Shift}");
    expect(within(view).getByText("Находка 2 из 3")).toBeInTheDocument();
    await userEvent.click(previous);
    expect(within(view).getByText("Находка 1 из 3")).toBeInTheDocument();

    const findings = within(within(view).getByRole("list", { name: "Находки" })).getAllByRole("button");
    await userEvent.click(findings[2]);
    expect(within(view).getByText("Находка 3 из 3")).toBeInTheDocument();
    expect(findings[2]).toHaveAttribute("aria-current", "true");
    expect(findings[0]).not.toHaveAttribute("aria-current");
  });

  it("switches between «Рядом» and «Одной колонкой», left side first, and keeps the choice for the next opening (С3)", async () => {
    const { unmount } = renderView();
    const view = await screen.findByRole("dialog", { name: "Сверка" });
    const split = within(view).getByRole("button", { name: "Рядом" });
    const unified = within(view).getByRole("button", { name: "Одной колонкой" });
    expect(split).toHaveAttribute("aria-pressed", "true");
    expect(unified).toHaveAttribute("aria-pressed", "false");

    await userEvent.click(unified);
    expect(unified).toHaveAttribute("aria-pressed", "true");
    const sides = within(view).getAllByRole("region");
    expect(sides.map((side) => side.getAttribute("aria-label"))).toEqual(["документация заказчика", "техническая документация"]);
    unmount();

    renderView();
    const again = await screen.findByRole("dialog", { name: "Сверка" });
    expect(within(again).getByRole("button", { name: "Одной колонкой" })).toHaveAttribute("aria-pressed", "true");
  });

  it("leaves the notebook's footnotes out of the finding's text, in the view and in the chat's question", async () => {
    const discussed: string[] = [];
    const [first, ...rest] = ITEMS;
    renderView(
      {
        ...COMPARISON,
        report: {
          ...COMPARISON.report,
          pairs: [
            {
              ...PAIRS[0],
              state: "checked",
              items: [{ ...first, text: "Заказчик просит русский [1], спека — английский [2, 5], код молчит [3-4]." }, ...rest],
            } as PairReport,
            PAIRS[1],
          ],
        },
      },
      { onDiscuss: (text) => discussed.push(text) },
    );

    const finding = await screen.findByRole("article", { name: "Находка 1" });
    expect(within(finding).getByText("Заказчик просит русский, спека — английский, код молчит.")).toBeInTheDocument();

    await userEvent.click(screen.getByRole("button", { name: "Обсудить в чате" }));
    expect(discussed[0]).toContain(": Заказчик просит русский, спека — английский, код молчит. Места:");
  });

  it("shows two places of one file as one excerpt, the lines between them folded once", async () => {
    const quotes = ["строка 1", "строка 3", "строка 12"];
    const [first] = ITEMS;
    const item = { ...first, text: "**Слои говорят разное:** язык иной.", places: [...quotes.map((quote) => place("client", CLIENT, Number(quote.split(" ")[1]), quote)), first.places[1]] };
    renderView({
      ...COMPARISON,
      report: { ...COMPARISON.report, pairs: [{ ...PAIRS[0], state: "checked", items: [item] } as PairReport] },
      places_now: [[[found(FILES, 0, 1, `${quotes[0]}\n`), found(FILES, 0, 3, quotes[1]), found(FILES, 0, 12, quotes[2]), found(FILES, 1, 2, SPEC_QUOTE)]]],
    });

    const finding = await screen.findByRole("article", { name: "Находка 1" });
    expect(within(finding).getByText("Язык иной.")).toBeInTheDocument();
    const client = within(finding).getByRole("region", { name: "документация заказчика" });
    expect(within(client).getAllByText("a.md")).toHaveLength(1);
    expect(within(client).getAllByText("строка 2")).toHaveLength(1);
    const folds = within(client).getAllByRole("button");
    expect(folds.map((fold) => fold.textContent)).toEqual(["⋯ 4 строки без расхождений — развернуть"]);

    await userEvent.click(folds[0]);
    expect(within(client).getByText("строка 7")).toBeInTheDocument();
    expect(within(client).queryByRole("button")).toBeNull();
  });

  describe("edges", () => {
    const BRIEF = "docs/client/brief.pdf";
    const PDF_QUOTE = "Отчёт о несоответствиях пишется на\nрусском";
    const EDGE_FILES: ComparedFile[] = [
      { path: CLIENT, page: null, text: CLIENT_TEXT },
      { path: BRIEF, page: 2, text: `Вторая страница брифа.\n\n${PDF_QUOTE}.` },
      { path: SPEC, page: null, text: SPEC_TEXT },
    ];
    const pdfPlace: Place = { ...place("client", BRIEF, 3, PDF_QUOTE), line_to: 4, page: 2 };
    const pdfNow: PlaceNow = { ...found(EDGE_FILES, 1, 3, PDF_QUOTE), line_to: 4 };
    const EDGES: ReportComparison = {
      path: REPORT,
      report: {
        started_at: "2026-12-12T12:00:00+02:00",
        commit: "abc1234def5678",
        pairs: [
          {
            left: "client",
            right: "tech_docs",
            state: "checked",
            items: [
              {
                number: 1,
                kind: "contradiction",
                text: "Язык отчёта расходится.",
                places: [
                  place("client", CLIENT, 4, CLIENT_QUOTE),
                  pdfPlace,
                  place("tech_docs", SPEC, 2, SPEC_QUOTE),
                  place("code", CODE, 3, CODE_QUOTE),
                  place("code", "src/lib.rs", 1, "mod report"),
                ],
              },
              { number: 2, kind: null, text: "Где-то есть расхождение.", places: [] },
              { number: 3, kind: "unrequested", text: "Спека описывает лишнее.", places: [place("tech_docs", SPEC, 2, SPEC_QUOTE)] },
            ],
          },
        ],
      },
      files: EDGE_FILES,
      places_now: [
        [
          [
            { ...found(EDGE_FILES, 0, 6, CLIENT_QUOTE), moved_from: [4, 4] },
            pdfNow,
            { state: "changed" },
            { state: "gone" },
            { state: "not_sent" },
          ],
          [],
          [found(EDGE_FILES, 2, 2, SPEC_QUOTE)],
        ],
      ],
    };

    it("numbers several places of a side, tells moved lines, a PDF page, a changed quote and a place of another layer (С2в–С2е)", async () => {
      renderView(EDGES);
      const finding = await screen.findByRole("article", { name: "Находка 1" });

      const client = within(finding).getByRole("region", { name: "документация заказчика" });
      expect(within(client).getByText("a.md")).toBeInTheDocument();
      expect(within(client).getByText("строки сдвинулись после сверки (было 4–4)")).toBeInTheDocument();
      expect(within(client).getByText("brief.pdf")).toHaveAttribute("title", BRIEF);
      expect(within(client).getByText("стр. 2")).toBeInTheDocument();
      expect(within(client).getByText("русском", { selector: "mark" })).toBeInTheDocument();

      const spec = within(finding).getByRole("region", { name: "техническая документация" });
      expect(within(spec).getByText("b.md")).toBeInTheDocument();
      expect(within(spec).getByText("Строка 2. Фрагмент изменён после сверки. Блокнот цитировал:")).toBeInTheDocument();
      expect(within(spec).getByText(SPEC_QUOTE, { selector: "blockquote" })).toBeInTheDocument();

      const also = within(finding).getByRole("region", { name: "код" });
      expect(within(also).getByText("report.rs")).toBeInTheDocument();
      expect(within(also).getByText("Строка 3. Файл больше не в проекте. Блокнот цитировал:")).toBeInTheDocument();
      expect(within(also).getByText("lib.rs")).toBeInTheDocument();
      expect(within(also).getByText("Строка 1. Файл в проекте, но сейчас не отправляется в блокнот. Блокнот цитировал:")).toBeInTheDocument();
    });

    it("tells a finding without exact lines and a side without a place (С2а, С2б)", async () => {
      renderView(EDGES);
      await screen.findByRole("article", { name: "Находка 1" });

      await userEvent.keyboard("{F7}");
      const bare = screen.getByRole("article", { name: "Находка 2" });
      expect(within(bare).getByText("без точных строк")).toBeInTheDocument();
      expect(within(bare).queryByRole("region")).not.toBeInTheDocument();

      await userEvent.keyboard("{F7}");
      const oneSided = screen.getByRole("article", { name: "Находка 3" });
      const client = within(oneSided).getByRole("region", { name: "документация заказчика" });
      expect(client).toHaveTextContent("Соответствующей строки нет — в этом слое об этом ничего не сказано");
    });

    it("says nothing was found, with the commit, and names the pairs that were not checked (С1а)", async () => {
      renderView({
        ...EDGES,
        report: {
          ...EDGES.report,
          pairs: [
            { left: "client", right: "tech_docs", state: "no_mismatches" },
            { left: "tech_docs", right: "code", state: "not_checked", missing: "code" },
            {
              left: "client",
              right: "code",
              state: "package_failed",
              layer: "client",
              package: "Документация заказчика",
              reason: "PDF не прочитан",
            },
          ],
        },
        places_now: [[], [], []],
      });

      const view = await screen.findByRole("dialog", { name: "Сверка" });
      expect(within(view).getByText("Несоответствий не найдено · коммит abc1234")).toBeInTheDocument();
      expect(within(view).getByText("техническая документация ↔ код: не проверена — нет кода")).toBeInTheDocument();
      expect(
        within(view).getByText("документация заказчика ↔ код: не проверена — пакет «Документация заказчика» не собран: PDF не прочитан"),
      ).toBeInTheDocument();
      expect(within(view).queryByText(/Находка \d+ из/)).not.toBeInTheDocument();
    });
  });
});
