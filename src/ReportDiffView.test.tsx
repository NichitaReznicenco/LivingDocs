import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { describe, expect, it, vi } from "vitest";

import type { Decision, DocumentView, Mismatch, PairReport, Place, PlaceNow, ReportComparison, Verdict } from "./api";
import { Picks, ReportDiffView } from "./ReportDiffView";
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
    place("client", CLIENT, 20, "Постоянный гость — тот, у кого уже было пять заказов"),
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
    { mismatch: DISCOUNT, places_now: [at(21), at(20), at(3), at(4), at(16)], verdict: null },
    { mismatch: TIPS, places_now: [at(3)], verdict: null },
  ],
};

type Props = Partial<Parameters<typeof ReportDiffView>[0]>;

async function openWindow(comparison: ReportComparison = COMPARISON, props: Props = {}, handlers: Handlers = {}) {
  const calls = mockWindow({ compare_report: () => comparison, ...handlers });
  const user = userEvent.setup();
  render(
    <ReportDiffView
      root={ROOT}
      path={REPORT}
      when="сегодня 08:37"
      chat="1"
      picks={{}}
      onPick={() => {}}
      onSend={() => Promise.resolve()}
      onClose={() => {}}
      onDiscuss={() => {}}
      onFailed={() => {}}
      {...props}
    />,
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
    expect(within(discount).getByText("Слои говорят разное. Кто прав?")).toBeInTheDocument();
    expect(layers(discount)).toEqual(["документация заказчика", "техническая документация", "код"]);
    const code = within(discount).getByRole("region", { name: "код" });
    expect(within(code).getAllByText("discount.ts")).toHaveLength(1);
    expect(within(code).getByRole("button", { name: `${CODE}:4 — открыть` })).toHaveTextContent("const REGULAR_DISCOUNT = 0.15;");
  });

  it("quotes a file's lines from top to bottom, whatever order the analysis found them in", async () => {
    const { view } = await openWindow();

    const client = within(mismatchOf(view, DISCOUNT)).getByRole("region", { name: "документация заказчика" });
    const lines = within(client).getAllByRole("button", { name: /— открыть$/ });
    expect(lines.map((line) => line.querySelector(".problem-number")!.textContent)).toEqual(["20", "21"]);
  });

  it("says a layer that keeps silent says nothing of it (С8)", async () => {
    const { view } = await openWindow();

    const tips = mismatchOf(view, TIPS);
    expect(layers(tips)).toEqual(["документация заказчика", "код"]);
    expect(within(tips).getByRole("region", { name: "документация заказчика" })).toHaveTextContent("Об этом ничего не сказано");
  });

  it("says the place was not found of a layer the notebook quoted, not that it keeps silent, and lets it be right", async () => {
    const lost: Mismatch = { ...TIPS, silent: ["tech_docs"], unplaced: ["client"] };
    const { view } = await openWindow({ ...COMPARISON, mismatches: [{ mismatch: lost, places_now: [at(3)], verdict: null }] });

    const shown = mismatchOf(view, lost);
    expect(layers(shown)).toEqual(["документация заказчика", "техническая документация", "код"]);
    const client = within(shown).getByRole("region", { name: "документация заказчика" });
    expect(client).toHaveTextContent("Место не найдено");
    expect(client).not.toHaveTextContent("Об этом ничего не сказано");
    expect(within(client).getByRole("radio", { name: "Верно: документация заказчика" })).toBeEnabled();
    expect(within(shown).getByRole("region", { name: "техническая документация" })).toHaveTextContent("Об этом ничего не сказано");
  });

  it("opens a file over itself at the quote by its name or a line, and Esc closes the two one by one (С2в)", async () => {
    const onClose = vi.fn();
    const file: DocumentView = { path: CODE, kind: "code", page: null, before: "", marked: "const REGULAR_AFTER_ORDERS = 3;", after: "\n" };
    const { user, view, calls } = await openWindow(COMPARISON, { onClose }, {
      open_place: () => file,
      file_problems: () => ({ text: "", problems: [], notes: [] }),
    });
    const code = within(mismatchOf(view, DISCOUNT)).getByRole("region", { name: "код" });

    await user.click(within(code).getByRole("button", { name: "discount.ts" }));

    const opened = await screen.findByRole("dialog", { name: CODE });
    await waitFor(() => expect(opened.querySelector("mark")).toHaveTextContent("const REGULAR_AFTER_ORDERS = 3;"));
    expect(callsOf(calls, "open_place")).toEqual([{ root: ROOT, place: DISCOUNT.places[2] }]);

    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog", { name: CODE })).not.toBeInTheDocument();
    expect(onClose).not.toHaveBeenCalled();
    await user.keyboard("{Escape}");
    expect(onClose).toHaveBeenCalledTimes(1);

    await user.click(within(code).getByRole("button", { name: `${CODE}:4 — открыть` }));
    await screen.findByRole("dialog", { name: CODE });
    expect(callsOf(calls, "open_place")[1]).toEqual({ root: ROOT, place: DISCOUNT.places[3] });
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
          verdict: null,
        },
      ],
    });

    expect(within(view).getByText("Несоответствие. Кто прав?")).toBeInTheDocument();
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
      mismatches: [{ mismatch: { kind: null, text: "Где-то расходится.", places: [], silent: [] }, places_now: [], verdict: null }],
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

  describe("«Кто прав?»", () => {
    const CLIENT_RIGHT: Verdict = { by: "layer", layer: "client" };
    const right = (article: HTMLElement, layer: string) => within(article).getByRole("radio", { name: `Верно: ${layer}` });
    const own = (article: HTMLElement) => within(article).getByRole("radio", { name: "Свой ответ" });

    /** The window with its picks kept as the feed keeps them. */
    function Kept({ onSend, start = {}, chat = "1" }: { onSend: (decisions: Decision[]) => Promise<void>; start?: Picks; chat?: string | null }) {
      const [picks, setPicks] = useState<Picks>(start);
      return (
        <ReportDiffView
          root={ROOT}
          path={REPORT}
          when="сегодня 08:37"
          chat={chat}
          picks={picks}
          onPick={(index, verdict) => setPicks((now) => ({ ...now, [index]: verdict }))}
          onSend={onSend}
          onClose={() => {}}
          onDiscuss={() => {}}
          onFailed={() => {}}
        />
      );
    }

    async function openKept(props: Partial<Parameters<typeof Kept>[0]> = {}, comparison = COMPARISON) {
      const calls = mockWindow({
        compare_report: () => comparison,
        open_place: () => ({ path: CODE, kind: "code", page: null, before: "", marked: null, after: "" }),
        file_problems: () => ({ text: "", problems: [], notes: [] }),
      });
      const onSend = props.onSend ?? vi.fn(() => Promise.resolve());
      const user = userEvent.setup();
      render(<Kept onSend={onSend} {...props} />);
      const view = await screen.findByRole("dialog", { name: "Сверка" });
      await within(view).findAllByRole("article");
      const send = within(view).getByRole("button", { name: "Отправить решение в чат" });
      return { user, view, send, onSend, calls };
    }

    it("sends each pick with its mismatch, the rest left for later (С3, С7)", async () => {
      const { user, view, send, onSend, calls } = await openKept();
      expect(callsOf(calls, "compare_report")).toEqual([{ root: ROOT, path: REPORT, chat: "1" }]);
      expect(view).toHaveTextContent("Решено 0 из 2. Остальные можно оставить на потом.");
      expect(send).toBeDisabled();

      await user.click(right(mismatchOf(view, DISCOUNT), "документация заказчика"));

      expect(right(mismatchOf(view, DISCOUNT), "документация заказчика")).toBeChecked();
      expect(mismatchOf(view, DISCOUNT)).toHaveTextContent("Не отправлено: верно у заказчика");
      expect(view).toHaveTextContent("Решено 1 из 2.");
      expect(onSend).not.toHaveBeenCalled();
      await user.click(send);
      expect(onSend).toHaveBeenCalledWith([{ mismatch: DISCOUNT, verdict: CLIENT_RIGHT }]);
    });

    it("lets the layer that keeps silent be right (С8)", async () => {
      const { user, view, send, onSend } = await openKept();

      await user.click(right(mismatchOf(view, TIPS), "документация заказчика"));
      await user.click(send);

      expect(onSend).toHaveBeenCalledWith([{ mismatch: TIPS, verdict: CLIENT_RIGHT }]);
    });

    it("picks a layer by a click anywhere on its row, but not on a quote, which opens its file", async () => {
      const { user, view, calls } = await openKept();
      const discount = mismatchOf(view, DISCOUNT);
      const code = within(discount).getByRole("region", { name: "код" });

      await user.click(within(code).getByRole("button", { name: `${CODE}:4 — открыть` }));
      expect(callsOf(calls, "open_place")).toEqual([{ root: ROOT, place: DISCOUNT.places[3] }]);
      expect(right(discount, "код")).not.toBeChecked();

      await user.click(within(code).getByText("код"));
      expect(right(discount, "код")).toBeChecked();
      await user.click(within(discount).getByRole("region", { name: "техническая документация" }));
      expect(right(discount, "техническая документация")).toBeChecked();
      expect(discount).toHaveTextContent("Не отправлено: верно в технической документации");
    });

    it("offers one's own answer as the last choice, and Esc there brings the earlier one back (С3а)", async () => {
      const { user, view } = await openKept();
      const discount = mismatchOf(view, DISCOUNT);
      const choices = within(within(discount).getByRole("radiogroup", { name: "Кто прав?" })).getAllByRole("radio");
      expect(choices.map((choice) => choice.getAttribute("aria-label"))).toEqual([
        "Верно: документация заказчика",
        "Верно: техническая документация",
        "Верно: код",
        "Свой ответ",
      ]);
      await user.click(right(discount, "код"));

      await user.click(within(discount).getByText("Никто не прав: напишу, как должно быть"));

      expect(within(discount).getByRole("textbox", { name: "Как должно быть?" })).toHaveFocus();
      expect(own(discount)).toBeChecked();
      expect(right(discount, "код")).not.toBeChecked();
      await user.keyboard("Скидка{Escape}");
      expect(within(discount).queryByRole("textbox")).not.toBeInTheDocument();
      expect(right(discount, "код")).toBeChecked();
      expect(own(discount)).toHaveFocus();
      expect(screen.getByRole("dialog", { name: "Сверка" })).toBeInTheDocument();
    });

    it("sends one's own answer, which another click opens to be changed (С3а)", async () => {
      const { user, view, send, onSend } = await openKept();
      const discount = mismatchOf(view, DISCOUNT);

      await user.click(own(discount));
      await user.keyboard(" Скидка 12% {Enter}");
      expect(own(discount)).toBeChecked();
      expect(discount).toHaveTextContent("Не отправлено: Скидка 12%");

      await user.click(own(discount));
      expect(within(discount).getByRole("textbox", { name: "Как должно быть?" })).toHaveValue("Скидка 12%");
      await user.keyboard(" с пятого заказа");
      await user.click(within(discount).getByRole("button", { name: "Готово" }));
      await user.click(send);
      expect(onSend).toHaveBeenCalledWith([{ mismatch: DISCOUNT, verdict: { by: "own", text: "Скидка 12% с пятого заказа" } }]);
    });

    it("sends one's own answer typed but not confirmed, not the layer picked before it", async () => {
      const { user, view, send, onSend } = await openKept();
      const discount = mismatchOf(view, DISCOUNT);
      await user.click(right(discount, "документация заказчика"));

      await user.click(own(discount));
      await user.keyboard("Скидка 12%");
      await user.click(send);

      expect(onSend).toHaveBeenCalledWith([{ mismatch: DISCOUNT, verdict: { by: "own", text: "Скидка 12%" } }]);
    });

    it("brings the earlier choice back when one's own answer is left empty", async () => {
      const { user, view, send, onSend } = await openKept();
      const discount = mismatchOf(view, DISCOUNT);
      await user.click(right(discount, "код"));

      await user.click(own(discount));
      await user.click(send);

      expect(within(discount).queryByRole("textbox")).not.toBeInTheDocument();
      expect(onSend).toHaveBeenCalledWith([{ mismatch: DISCOUNT, verdict: { by: "layer", layer: "code" } }]);
    });

    it("leaves a decision sent already as it is when its row is clicked again", async () => {
      const [first, ...rest] = COMPARISON.mismatches;
      const { user, view, send } = await openKept({}, { ...COMPARISON, mismatches: [{ ...first, verdict: CLIENT_RIGHT }, ...rest] });
      const discount = mismatchOf(view, DISCOUNT);

      await user.click(within(discount).getByRole("region", { name: "документация заказчика" }));
      expect(discount).toHaveTextContent("Решено: верно у заказчика");

      await user.click(own(discount));
      await user.click(right(discount, "документация заказчика"));
      expect(discount).toHaveTextContent("Решено: верно у заказчика");
      expect(send).toBeDisabled();
    });

    it("lets a layer be picked while one's own answer is typed", async () => {
      const { user, view } = await openKept();
      const discount = mismatchOf(view, DISCOUNT);

      await user.click(own(discount));
      await user.click(right(discount, "код"));

      expect(within(discount).queryByRole("textbox")).not.toBeInTheDocument();
      expect(right(discount, "код")).toBeChecked();
      expect(own(discount)).not.toBeChecked();
    });

    it("shows what the chat has decided already, and lets it be decided anew (С3б, С3в, С12)", async () => {
      const [first, ...rest] = COMPARISON.mismatches;
      const { user, view, send, onSend } = await openKept({}, { ...COMPARISON, mismatches: [{ ...first, verdict: CLIENT_RIGHT }, ...rest] });
      const discount = mismatchOf(view, DISCOUNT);

      expect(right(discount, "документация заказчика")).toBeChecked();
      expect(discount).toHaveTextContent("Решено: верно у заказчика");
      expect(view).toHaveTextContent("Решено 1 из 2.");
      expect(send).toBeDisabled();

      await user.click(right(discount, "код"));
      await user.click(send);
      expect(onSend).toHaveBeenCalledWith([{ mismatch: DISCOUNT, verdict: { by: "layer", layer: "code" } }]);
    });

    it("keeps the picks and says why when they could not be sent, and holds sending with no chat open", async () => {
      const { user, view, send } = await openKept({
        onSend: () => Promise.reject({ kind: "internal", message: "Запись чатов повреждена" }),
        start: { 0: CLIENT_RIGHT },
      });

      await user.click(send);

      expect(await within(view).findByRole("alert")).toHaveTextContent("Запись чатов повреждена");
      expect(right(mismatchOf(view, DISCOUNT), "документация заказчика")).toBeChecked();
      expect(send).toBeEnabled();
    });

    it("has nowhere to send without an open chat", async () => {
      const { send } = await openKept({ chat: null, start: { 0: CLIENT_RIGHT } });

      expect(send).toBeDisabled();
    });
  });
});
