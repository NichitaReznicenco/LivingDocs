import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import type { DocumentView, Mismatch, PairReport, Place, PlaceNow, ReportComparison } from "./api";
import { ReportDiffView } from "./ReportDiffView";
import { callsOf, Handlers, mockWindow } from "./test-backend";

const ROOT = "D:\\LivingDocs";
const REPORT = "docs/mismatches/2026-12-23-0837.md";
const CLIENT = "docs/client/features/F-002-regular-guest-discount.md";
const DOCS = "docs/architecture.md";
const CODE = "src/discount.ts";

const PACKAGES: Record<Place["layer"], string> = {
  client: "Документация заказчика",
  tech_docs: "Обзор проекта",
  code: "Код: src",
};

const place = (layer: Place["layer"], path: string, line: number, cited_text: string): Place => ({
  layer,
  package: PACKAGES[layer],
  path,
  line_from: line,
  line_to: line,
  cited_text,
  footnotes: [1],
});

const at = (line: number): PlaceNow => ({
  state: "found",
  file: 0,
  line_from: line,
  line_to: line,
  mark_from: 0,
  mark_to: 1,
  moved_from: null,
});

const DISCOUNT: Mismatch = {
  kind: "contradiction",
  text: "Заказчик просил скидку 10% с шестого заказа, а код даёт 15% уже с четвёртого.",
  places: [
    place("client", CLIENT, 21, "Постоянный гость получает скидку 10% на весь заказ"),
    place("code", CODE, 3, "const REGULAR_AFTER_ORDERS = 3;"),
    place("code", CODE, 4, "const REGULAR_DISCOUNT = 0.15;"),
    place("tech_docs", DOCS, 16, "Постоянный гость получает скидку 5% на весь заказ."),
  ],
  silent: [],
};
const TIPS: Mismatch = {
  kind: "unrequested",
  text: "В коде есть чаевые бариста, о которых заказчик не просил.",
  places: [place("code", "src/tips.ts", 3, "export function withTip(")],
  silent: ["client"],
};

const PAIRS: PairReport[] = [
  { left: "client", right: "tech_docs", state: "no_mismatches" },
  { left: "client", right: "code", state: "checked", items: [] },
];

const COMPARISON: ReportComparison = {
  path: REPORT,
  report: { started_at: "2026-12-23T08:37:00+02:00", commit: "abc1234def5678", pairs: PAIRS },
  files: [],
  places_now: [],
  mismatches: [
    { mismatch: DISCOUNT, places_now: [at(21), at(3), at(4), at(16)] },
    { mismatch: TIPS, places_now: [at(3)] },
  ],
};

type Props = Partial<Parameters<typeof ReportDiffView>[0]>;

async function openWindow(comparison: ReportComparison = COMPARISON, props: Props = {}, handlers: Handlers = {}) {
  const calls = mockWindow({ compare_report: () => comparison, ...handlers });
  const user = userEvent.setup();
  render(
    <ReportDiffView root={ROOT} path={REPORT} when="сегодня 08:37" onClose={() => {}} onDiscuss={() => {}} onFailed={() => {}} {...props} />,
  );
  const view = await screen.findByRole("dialog", { name: "Сверка" });
  await waitFor(() => expect(within(view).queryByText("Открываю…")).not.toBeInTheDocument());
  return { user, view, calls };
}

const mismatchOf = (view: HTMLElement, { text }: Mismatch) => within(view).getByRole("article", { name: text });
const layers = (article: HTMLElement) => within(article).getAllByRole("region").map((side) => side.getAttribute("aria-label"));

describe("«Сверка»", () => {
  it("is a modal window with each mismatch once and its layers side by side, the client's word first (С2)", async () => {
    const { view } = await openWindow();

    expect(view).toHaveAttribute("aria-modal", "true");
    expect(within(view).getByText("сегодня 08:37, 2 несоответствия")).toHaveAttribute("title", "коммит abc1234");
    expect(within(view).getAllByRole("article")).toHaveLength(2);
    const discount = mismatchOf(view, DISCOUNT);
    expect(within(discount).getByText("Слои говорят разное")).toBeInTheDocument();
    expect(layers(discount)).toEqual(["документация заказчика", "техническая документация", "код"]);
    const code = within(discount).getByRole("region", { name: "код" });
    expect(within(code).getAllByText("discount.ts")).toHaveLength(1);
    expect(within(code).getByRole("button", { name: `${CODE}:4 — открыть` })).toHaveTextContent("const REGULAR_DISCOUNT = 0.15;");
  });

  it("says a layer that keeps silent says nothing of it (С8)", async () => {
    const { view } = await openWindow();

    const tips = mismatchOf(view, TIPS);
    expect(layers(tips)).toEqual(["документация заказчика", "код"]);
    expect(within(tips).getByRole("region", { name: "документация заказчика" })).toHaveTextContent("Об этом ничего не сказано");
  });

  it("opens a file over itself at the quote by its name or a line, and Esc closes the two one by one (С2в)", async () => {
    const onClose = vi.fn();
    const file: DocumentView = { path: CODE, kind: "code", page: null, before: "", marked: "const REGULAR_AFTER_ORDERS = 3;", after: "\n" };
    const { user, view, calls } = await openWindow(COMPARISON, { onClose }, {
      open_citation: () => file,
      file_problems: () => ({ text: "", problems: [], notes: [] }),
    });
    const code = within(mismatchOf(view, DISCOUNT)).getByRole("region", { name: "код" });

    await user.click(within(code).getByRole("button", { name: "discount.ts" }));

    const opened = await screen.findByRole("dialog", { name: CODE });
    await waitFor(() => expect(opened.querySelector("mark")).toHaveTextContent("const REGULAR_AFTER_ORDERS = 3;"));
    expect(callsOf(calls, "open_citation")).toEqual([
      { root: ROOT, package: "Код: src", citedText: "const REGULAR_AFTER_ORDERS = 3;" },
    ]);

    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog", { name: CODE })).not.toBeInTheDocument();
    expect(onClose).not.toHaveBeenCalled();
    await user.keyboard("{Escape}");
    expect(onClose).toHaveBeenCalledTimes(1);

    await user.click(within(code).getByRole("button", { name: `${CODE}:4 — открыть` }));
    await screen.findByRole("dialog", { name: CODE });
    expect(callsOf(calls, "open_citation")[1]).toMatchObject({ citedText: "const REGULAR_DISCOUNT = 0.15;" });
  });

  it("numbers a line as its file reads now, a PDF by its page, and says why a quote is not there any more", async () => {
    const pdf: Place = { ...place("client", "docs/client/brief.pdf", 3, "Отчёт пишется на русском"), page: 2 };
    const moved = place("tech_docs", DOCS, 4, "Отчёт пишется на английском");
    const gone = place("code", "src/old.ts", 1, "mod report");
    const hidden = place("code", "src/lib.ts", 7, "export {}");
    const changed = place("code", CODE, 9, "let x = 1;");
    const { view } = await openWindow({
      ...COMPARISON,
      mismatches: [
        {
          mismatch: { kind: null, text: "Язык отчёта разный.", places: [pdf, moved, gone, hidden, changed], silent: [] },
          places_now: [at(3), at(11), { state: "gone" }, { state: "not_sent" }, { state: "changed" }],
        },
      ],
    });

    expect(within(view).getByText("Несоответствие")).toBeInTheDocument();
    expect(within(view).getByRole("button", { name: "docs/client/brief.pdf, стр. 2 — открыть" })).toBeInTheDocument();
    expect(within(view).getByRole("button", { name: `${DOCS}:11 — открыть` })).toBeInTheDocument();
    const code = within(view).getByRole("region", { name: "код" });
    expect(code).toHaveTextContent("Файла больше нет в проекте");
    expect(code).toHaveTextContent("Файл в проекте, но сейчас не отправляется в блокнот");
    expect(code).toHaveTextContent("Место изменилось после сверки");
  });

  it("tells a mismatch without exact lines", async () => {
    const { view } = await openWindow({
      ...COMPARISON,
      mismatches: [{ mismatch: { kind: null, text: "Где-то расходится.", places: [], silent: [] }, places_now: [] }],
    });

    expect(mismatchOf(view, { kind: null, text: "Где-то расходится.", places: [], silent: [] })).toHaveTextContent("без точных строк");
  });

  it("says nothing was found, then names the pairs not checked and the files left out (С9)", async () => {
    const { view } = await openWindow({
      ...COMPARISON,
      report: {
        ...COMPARISON.report,
        pairs: [
          { left: "client", right: "tech_docs", state: "no_mismatches" },
          { left: "tech_docs", right: "code", state: "not_checked", missing: "code" },
          { left: "client", right: "code", state: "package_failed", layer: "client", package: "Документация заказчика", reason: "PDF не прочитан" },
        ],
        warnings: [{ package: "Документация заказчика", text: "docs/client/originals/scan.pdf — нет текстового слоя, файл пропущен" }],
      },
      mismatches: [],
    });

    expect(within(view).getByText("Несоответствий не найдено")).toBeInTheDocument();
    expect(within(view).getByText("сегодня 08:37")).toBeInTheDocument();
    expect(within(view).getByText("техническая документация ↔ код: не проверена — нет кода")).toBeInTheDocument();
    expect(
      within(view).getByText("документация заказчика ↔ код: не проверена — пакет «Документация заказчика» не собран: PDF не прочитан"),
    ).toBeInTheDocument();
    expect(
      within(view).getByText("«Документация заказчика»: docs/client/originals/scan.pdf — нет текстового слоя, файл пропущен"),
    ).toBeInTheDocument();
  });
});
