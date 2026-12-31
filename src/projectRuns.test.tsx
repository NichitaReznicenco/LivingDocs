import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { mockConvertFileSrc } from "@tauri-apps/api/mocks";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { AnalysisState, CommandError, CreationKind, DiscussionStep, FeedItem, ProjectSummary, SavedReport } from "./api";
import { NO_ACTIONS } from "./feedActions";
import type { ActionSet } from "./feedActions";
import { FeedPanel } from "./FeedPanel";
import { callsOf, Handlers, mockWindow } from "./test-backend";

const ROOT = "D:\\LivingDocs";
const OTHER = "D:\\Other";
const CANCELLED: CommandError = { kind: "cancelled", message: "Создание отменено" };
const BUSY: CommandError = { kind: "busy", message: "Синхронизация или анализ уже идут — дождитесь итога" };
const SUMMARY: ProjectSummary = {
  answer: { answer: "Сводка", citations: [] },
  warnings: [],
  path: "docs/summaries/2026-12-09-1500.md",
};
const REPORT: SavedReport = {
  path: "docs/mismatches/2026-12-09-1500.md",
  report: { started_at: "2026-12-09T15:00:00+02:00", commit: null, pairs: [] },
};
const made = (kind: "summary" | "report", path: string): FeedItem => ({
  kind,
  path,
  at: "2026-12-09T15:00:00+02:00",
  chat: null,
  deletable: true,
});

type Props = Partial<Parameters<typeof FeedPanel>[0]>;
type Name = "Сводка" | "Сверка";

const WRITING_A_DOCUMENT: ActionSet = { actions: [], creating: [{ kind: "doc", stage: "generating", startedAt: null }] };

/** A command left hanging until the test ends it. */
function hanging<T>() {
  let resolve: (value: T) => void = () => {};
  let reject: (error: CommandError) => void = () => {};
  const run = () =>
    new Promise<T>((done, fail) => {
      resolve = done;
      reject = fail;
    });
  return { run, end: (value: T) => act(async () => resolve(value)), refuse: (error: CommandError) => reject(error) };
}

async function settle() {
  await act(async () => {});
  await act(async () => {});
}

async function openFeed(handlers: Handlers, props: Props = {}) {
  const calls = mockWindow(handlers);
  const view = render(<FeedPanel root={ROOT} provider="fake" {...props} />);
  await settle();
  return { calls, show: (next: Props) => view.rerender(<FeedPanel root={ROOT} provider="fake" {...props} {...next} />) };
}

async function poll() {
  await act(async () => {
    vi.advanceTimersByTime(1_000);
  });
  await settle();
}

const button = (name: Name) => screen.getByRole("button", { name });
const notice = (name: Name) => screen.getByRole("group", { name: `Итог запуска: ${name}` });
const expectNoNotice = (name: Name) =>
  expect(screen.queryByRole("group", { name: `Итог запуска: ${name}` })).not.toBeInTheDocument();
const creating = () => screen.queryByRole("progressbar", { name: "Этап создания" })?.closest(".feed-creating") ?? null;

async function press(name: Name) {
  fireEvent.click(button(name));
  await settle();
}

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date", "setTimeout", "clearTimeout", "setInterval", "clearInterval"] });
  vi.setSystemTime(new Date("2026-12-09T15:00:00+02:00"));
  mockConvertFileSrc("windows");
});

afterEach(() => {
  vi.useRealTimers();
});

describe("a summary or an analysis run from the feed (С1)", () => {
  it("asks for the summary of the project alone, shows its stages and puts its card into the feed", async () => {
    const summary = hanging<ProjectSummary>();
    let step: DiscussionStep | null = null;
    let running: CreationKind[] = [];
    let items: FeedItem[] = [];
    const { calls } = await openFeed({
      summarize_project: summary.run,
      creations_running: () => running,
      discussion_step: () => step,
      project_feed: () => items,
    });

    await press("Сводка");
    running = ["summary"];

    expect(callsOf(calls, "summarize_project")).toEqual([{ root: ROOT }]);
    expect(creating()).toHaveTextContent("Сводка: шаг 1 из 3 · отправка");
    step = "asking";
    await poll();
    expect(creating()).toHaveTextContent("шаг 2 из 3 · генерация");
    step = "saving";
    await poll();
    expect(creating()).toHaveTextContent("шаг 3 из 3 · сохранение");

    items = [made("summary", SUMMARY.path)];
    await summary.end(SUMMARY);
    await settle();
    expect(creating()).toBeNull();
    expect(screen.getByRole("button", { name: "Открыть: Сводка 2026-12-09-1500.md" })).toBeInTheDocument();
    expectNoNotice("Сводка");
  });

  it("runs the analysis at the stage the app tells and puts its card into the feed", async () => {
    const analysis = hanging<SavedReport>();
    let state: AnalysisState = { state: "idle" };
    let items: FeedItem[] = [];
    const { calls } = await openFeed({ analyze: analysis.run, analysis_state: () => state, project_feed: () => items });

    await press("Сверка");

    expect(callsOf(calls, "analyze")).toEqual([{ root: ROOT }]);
    state = { state: "running", step: "вопрос 2 из 3: документация заказчика ↔ код", stage: "generating" };
    await poll();
    expect(creating()).toHaveTextContent("Сверка: шаг 2 из 3 · генерация");

    state = { state: "idle" };
    await poll();
    expect(creating(), "the command, not the poll, tells the end of a run started here").not.toBeNull();
    items = [made("report", REPORT.path)];
    await analysis.end(REPORT);
    await settle();
    expect(creating()).toBeNull();
    expect(screen.getByRole("button", { name: "Открыть: Сверка 2026-12-09-1500.md" })).toBeInTheDocument();
  });

  it("holds both while either runs, and a question of the chat holds both too", async () => {
    const summary = hanging<ProjectSummary>();
    const { show } = await openFeed({ summarize_project: summary.run });

    await press("Сводка");
    expect(button("Сводка")).toBeDisabled();
    expect(button("Сверка")).toBeDisabled();
    await summary.end(SUMMARY);
    expect(button("Сверка")).toBeEnabled();

    show({ asking: true });
    expect(button("Сводка")).toBeDisabled();
    expect(button("Сверка")).toBeDisabled();
  });

  it("holds both without consent and says why, and while a sync runs", async () => {
    const { show } = await openFeed({}, { notebookConsent: "missing" });

    expect(button("Сводка")).toBeDisabled();
    expect(button("Сводка")).toHaveAccessibleDescription(
      "Сводка недоступна: отправка в Gemini Notebook не разрешена для этого проекта.",
    );
    expect(button("Сверка")).toBeDisabled();
    expect(button("Сверка")).toHaveAccessibleDescription(
      "3 вопроса блокноту Анализ недоступен: отправка в Gemini Notebook не разрешена для этого проекта.",
    );

    show({ notebookConsent: "given", syncing: true });
    expect(button("Сводка")).toBeDisabled();
    expect(button("Сверка")).toBeDisabled();
  });

  it("holds the summary while the chat writes a document, says why, and leaves the analysis free", async () => {
    const { show } = await openFeed({}, { chatActions: WRITING_A_DOCUMENT });

    expect(button("Сводка")).toBeDisabled();
    expect(button("Сводка")).toHaveAccessibleDescription("Сводка недоступна, пока пишется документ.");
    expect(button("Сверка")).toBeEnabled();

    show({ chatActions: NO_ACTIONS });
    expect(button("Сводка")).toBeEnabled();
    expect(button("Сводка")).not.toHaveAccessibleDescription(expect.stringContaining("пишется документ"));
  });

  it("shows how far the notebook is behind the project once the summary is made", async () => {
    const behind = "Блокнот отстаёт от проекта на 2 коммита: сводка не знает о последних изменениях";
    const onRunTold = vi.fn();
    await openFeed({ summarize_project: () => ({ ...SUMMARY, warnings: [behind] }) }, { onRunTold });

    await press("Сводка");

    expect(onRunTold).toHaveBeenCalledTimes(1);

    expect(notice("Сводка")).toHaveTextContent(behind);
    expect(within(notice("Сводка")).queryByRole("alert")).not.toBeInTheDocument();
  });
});

describe("a run that failed or was stopped (С1а)", () => {
  it("tells why the summary failed and runs it again from there", async () => {
    let tries = 0;
    const onRunTold = vi.fn();
    const { calls } = await openFeed(
      {
        summarize_project: () => {
          tries += 1;
          if (tries === 1) throw { kind: "provider", message: "Блокнот недоступен" } satisfies CommandError;
          return SUMMARY;
        },
      },
      { onRunTold },
    );

    await press("Сводка");
    expect(within(notice("Сводка")).getByRole("alert")).toHaveTextContent("Блокнот недоступен");
    expect(onRunTold).toHaveBeenCalledTimes(1);

    fireEvent.click(within(notice("Сводка")).getByRole("button", { name: "Запустить снова" }));
    await settle();
    expect(callsOf(calls, "summarize_project")).toHaveLength(2);
    expectNoNotice("Сводка");
  });

  it("hints to sync first when the project was never synced", async () => {
    const message = "Проект ещё не синхронизирован — дождитесь «Знания актуальны» в шапке чата";
    await openFeed({
      summarize_project: () => {
        throw { kind: "not_synced", message } satisfies CommandError;
      },
    });

    await press("Сводка");

    expect(within(notice("Сводка")).getByRole("status")).toHaveTextContent(message);
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it.each([
    ["Сводка", "summary", "summarize_project"],
    ["Сверка", "analysis", "analyze"],
  ] as const)("tells «%s» was stopped for 8 seconds, with a way to run it again", async (name, kind, command) => {
    const run = hanging<never>();
    const { calls } = await openFeed({
      [command]: run.run,
      cancel_creation: () => {
        run.refuse(CANCELLED);
        return null;
      },
    });
    await press(name);

    fireEvent.click(screen.getByRole("button", { name: new RegExp(`^Остановить создание: ${name}`) }));
    await settle();

    expect(callsOf(calls, "cancel_creation")).toEqual([{ root: ROOT, kind }]);
    expect(notice(name)).toHaveTextContent(`${name}: создание отменено, блокнот остановлен`);
    expect(within(notice(name)).getByRole("button", { name: "Запустить снова" })).toBeEnabled();
    await act(async () => {
      vi.advanceTimersByTime(8_100);
    });
    expectNoNotice(name);
  });
});

describe("a failed run beside a document being written", () => {
  it("holds «Запустить снова» of the summary until the document is done, and never that of the analysis", async () => {
    const refuse = () => {
      throw BUSY;
    };
    const { show } = await openFeed({ summarize_project: refuse, analyze: refuse });
    await press("Сводка");
    await press("Сверка");
    const again = (name: Name) => within(notice(name)).getByRole("button", { name: "Запустить снова" });

    show({ chatActions: WRITING_A_DOCUMENT });
    expect(again("Сводка")).toBeDisabled();
    expect(again("Сверка")).toBeEnabled();

    show({ chatActions: NO_ACTIONS });
    expect(again("Сводка")).toBeEnabled();
  });
});

describe("a run found going when the window opens (С11)", () => {
  it("shows a summary still running without a time, and its card once it ends", async () => {
    let running: CreationKind[] = ["summary"];
    let items: FeedItem[] = [];
    await openFeed({ creations_running: () => running, discussion_step: () => "asking", project_feed: () => items });

    expect(creating()).toHaveTextContent("Сводка: шаг 2 из 3 · генерация");
    expect(screen.getByRole("button", { name: "Остановить создание: Сводка" })).toBeInTheDocument();
    expect(button("Сводка")).toBeDisabled();

    running = [];
    items = [made("summary", SUMMARY.path)];
    await poll();
    expect(creating()).toBeNull();
    expect(screen.getByRole("button", { name: /^Открыть: Сводка/ })).toBeInTheDocument();
    expect(button("Сводка")).toBeEnabled();
  });

  it("shows an analysis still running at its stage, and its card once it ends", async () => {
    let state: AnalysisState = { state: "running", step: "точные строки", stage: "saving" };
    let items: FeedItem[] = [];
    await openFeed({ analysis_state: () => state, project_feed: () => items });

    expect(creating()).toHaveTextContent("Сверка: шаг 3 из 3 · сохранение");

    state = { state: "idle" };
    items = [made("report", REPORT.path)];
    await poll();
    expect(creating()).toBeNull();
    expect(screen.getByRole("button", { name: /^Открыть: Сверка/ })).toBeInTheDocument();
  });

  it("does not take a draft of a chat for a summary", async () => {
    await openFeed({ creations_running: () => ["draft"], discussion_step: () => "planning" });

    expect(creating()).toBeNull();
    expect(button("Сводка")).toBeEnabled();
  });

  it("tells why an analysis failed before the window opened, in its folder only", async () => {
    const failed: AnalysisState = { state: "failed", kind: "provider", message: "Анализ остановился на шаге «точные строки»: сбой" };
    const onRunTold = vi.fn();
    const { show } = await openFeed(
      { analysis_state: ({ root }) => (root === ROOT ? failed : { state: "idle" }) },
      { onRunTold },
    );
    expect(within(notice("Сверка")).getByRole("alert")).toHaveTextContent("сбой");
    expect(onRunTold, "an old failure does not unfold the feed").not.toHaveBeenCalled();

    show({ root: OTHER });
    await settle();
    expectNoNotice("Сверка");
  });

  it("starts the summary again at once after stopping the one it found, before the app has unwound it", async () => {
    const { calls } = await openFeed({
      creations_running: () => ["summary"],
      cancel_creation: () => null,
      summarize_project: () => new Promise(() => {}),
    });

    fireEvent.click(screen.getByRole("button", { name: "Остановить создание: Сводка" }));
    await settle();
    fireEvent.click(within(notice("Сводка")).getByRole("button", { name: "Запустить снова" }));
    await settle();

    expect(callsOf(calls, "summarize_project")).toHaveLength(1);
  });

  it("tells an analysis it found was stopped once the app has unwound it", async () => {
    let state: AnalysisState = { state: "running", step: "синхронизация", stage: "sending" };
    await openFeed({ analysis_state: () => state, cancel_creation: () => null });

    fireEvent.click(screen.getByRole("button", { name: "Остановить создание: Сверка" }));
    await settle();
    expect(creating()).not.toBeNull();
    state = { state: "idle" };
    await poll();

    expect(notice("Сверка")).toHaveTextContent("Сверка: создание отменено");
  });

  it("tells a run it found was stopped, not made, once the consent is withdrawn", async () => {
    let state: AnalysisState = { state: "running", step: "вопрос 1 из 3", stage: "generating" };
    let kinds = ["summary"];
    const { show } = await openFeed({ analysis_state: () => state, creations_running: () => kinds });

    show({ notebookConsent: "missing" });
    state = { state: "idle" };
    kinds = [];
    await poll();

    expect(notice("Сверка")).toHaveTextContent("Сверка: создание отменено");
    expect(notice("Сводка")).toHaveTextContent("Сводка: создание отменено");
  });

  const UNAVAILABLE: CommandError = { kind: "provider", message: "Блокнот недоступен: отказ" };

  it("tells why the summary it found running failed, and runs it again from there", async () => {
    let running: CreationKind[] = ["summary"];
    let failure: CommandError | null = null;
    const onRunTold = vi.fn();
    const { calls } = await openFeed(
      { creations_running: () => running, summary_failure: () => failure, summarize_project: () => SUMMARY },
      { onRunTold },
    );

    running = [];
    failure = UNAVAILABLE;
    await poll();

    expect(creating()).toBeNull();
    expect(within(notice("Сводка")).getByRole("alert")).toHaveTextContent(`Сводка. ${UNAVAILABLE.message}`);
    expect(onRunTold, "the folded feed unfolds").toHaveBeenCalledTimes(1);

    fireEvent.click(within(notice("Сводка")).getByRole("button", { name: "Запустить снова" }));
    await settle();
    expect(callsOf(calls, "summarize_project")).toHaveLength(1);
    expectNoNotice("Сводка");
  });

  it("hints to sync first when the summary it found running was never synced", async () => {
    let running: CreationKind[] = ["summary"];
    const message = "Проект ещё не синхронизирован — дождитесь «Знания актуальны» в шапке чата";
    await openFeed({
      creations_running: () => running,
      summary_failure: () => (running.length === 0 ? { kind: "not_synced", message } : null),
    });

    running = [];
    await poll();

    expect(within(notice("Сводка")).getByRole("status")).toHaveTextContent(message);
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("tells why a summary failed before the window opened, in its folder and mode only, until the next one", async () => {
    const onRunTold = vi.fn();
    const { show } = await openFeed(
      {
        summary_failure: ({ root }) => (root === ROOT ? UNAVAILABLE : null),
        summarize_project: () => new Promise(() => {}),
      },
      { onRunTold },
    );
    expect(within(notice("Сводка")).getByRole("alert")).toHaveTextContent(UNAVAILABLE.message);
    expect(onRunTold, "an old failure does not unfold the feed").not.toHaveBeenCalled();

    show({ root: OTHER });
    await settle();
    expectNoNotice("Сводка");
    show({ root: ROOT });
    await settle();
    expect(notice("Сводка")).toHaveTextContent(UNAVAILABLE.message);

    await press("Сводка");
    expectNoNotice("Сводка");
  });

  it("asks why the summary ended only once told it no longer runs", async () => {
    let answer: (kinds: CreationKind[]) => void = () => {};
    const { calls } = await openFeed({
      creations_running: () => new Promise<CreationKind[]>((resolve) => (answer = resolve)),
    });
    expect(callsOf(calls, "summary_failure"), "a failure kept meanwhile would be missed").toEqual([]);

    await act(async () => answer([]));
    await settle();

    expect(callsOf(calls, "summary_failure")).toEqual([{ root: ROOT }]);
  });

  it("does not bring back a failure that an analysis started since has cleared", async () => {
    const answers: Array<(found: AnalysisState) => void> = [];
    await openFeed({
      analysis_state: () => new Promise<AnalysisState>((resolve) => answers.push(resolve)),
      analyze: () => new Promise<SavedReport>(() => {}),
    });

    await press("Сверка");
    await act(async () => answers[0]({ state: "failed", kind: "provider", message: "Прежний сбой анализа" }));

    expect(screen.queryByText("Прежний сбой анализа")).not.toBeInTheDocument();
  });
});

describe("a run that ended while the window loaded (С1)", () => {
  const UNAVAILABLE: CommandError = { kind: "provider", message: "Блокнот недоступен: отказ" };
  const FAILED_ANALYSIS: AnalysisState = { state: "failed", kind: "provider", message: "Анализ остановился: сбой" };
  const never = () => new Promise<never>(() => {});

  /** The window reloaded: all it held is gone, what it kept in `sessionStorage` stays. */
  async function reload(handlers: Handlers, props: Props = {}) {
    cleanup();
    const onRunTold = vi.fn();
    const opened = await openFeed(handlers, { onRunTold, ...props });
    return { ...opened, onRunTold };
  }

  it("unfolds the feed for a failed summary this window started, once only", async () => {
    await openFeed({ summarize_project: never });
    await press("Сводка");

    const first = await reload({ summary_failure: () => UNAVAILABLE });
    expect(notice("Сводка")).toHaveTextContent(UNAVAILABLE.message);
    expect(first.onRunTold).toHaveBeenCalledTimes(1);

    const second = await reload({ summary_failure: () => UNAVAILABLE });
    expect(notice("Сводка")).toHaveTextContent(UNAVAILABLE.message);
    expect(second.onRunTold, "an old failure by now").not.toHaveBeenCalled();
  });

  it("unfolds it for a summary found running before the reload", async () => {
    await openFeed({ creations_running: () => ["summary"] });

    const { onRunTold } = await reload({ summary_failure: () => UNAVAILABLE });

    expect(onRunTold).toHaveBeenCalledTimes(1);
  });

  it("does the same for an analysis", async () => {
    await openFeed({ analyze: never });
    await press("Сверка");

    const { onRunTold } = await reload({ analysis_state: () => FAILED_ANALYSIS });

    expect(notice("Сверка")).toHaveTextContent("сбой");
    expect(onRunTold).toHaveBeenCalledTimes(1);
  });

  it("leaves the feed folded for a failure the window had already heard", async () => {
    await openFeed({
      summarize_project: () => {
        throw UNAVAILABLE;
      },
    });
    await press("Сводка");

    const { onRunTold } = await reload({ summary_failure: () => UNAVAILABLE });

    expect(onRunTold).not.toHaveBeenCalled();
  });

  it("leaves it folded for a run it found going and saw end", async () => {
    let running: CreationKind[] = ["summary"];
    await openFeed({ creations_running: () => running, summary_failure: () => (running.length === 0 ? UNAVAILABLE : null) });
    running = [];
    await poll();

    const { onRunTold } = await reload({ summary_failure: () => UNAVAILABLE });

    expect(onRunTold).not.toHaveBeenCalled();
  });

  it("leaves it folded after a summary the person stopped once found", async () => {
    await openFeed({ creations_running: () => ["summary"], cancel_creation: () => null });
    fireEvent.click(screen.getByRole("button", { name: "Остановить создание: Сводка" }));
    await settle();

    const { onRunTold } = await reload({ summary_failure: () => UNAVAILABLE });

    expect(onRunTold).not.toHaveBeenCalled();
  });

  it("tells nothing of a summary made while the window loaded, and reads the feed again for its card", async () => {
    await openFeed({ summarize_project: never });
    await press("Сводка");

    let items: FeedItem[] = [];
    const { onRunTold } = await reload({
      project_feed: () => items,
      summary_failure: () => {
        items = [made("summary", SUMMARY.path)];
        return null;
      },
    });

    expect(screen.getByRole("button", { name: /^Открыть: Сводка/ })).toBeInTheDocument();
    expectNoNotice("Сводка");
    expect(onRunTold).not.toHaveBeenCalled();
    const later = await reload({ summary_failure: () => UNAVAILABLE });
    expect(later.onRunTold, "that run is over and heard of").not.toHaveBeenCalled();
  });

  it("keeps it for the run's own mode: the other one tells nothing of it", async () => {
    await openFeed({ summarize_project: never });
    await press("Сводка");

    const { onRunTold } = await reload({ summary_failure: () => UNAVAILABLE }, { provider: "notebooklm" });

    expect(onRunTold).not.toHaveBeenCalled();
  });

  it("leaves a run still waiting here to tell of its own end, once", async () => {
    const summary = hanging<ProjectSummary>();
    let failure: CommandError | null = null;
    const onRunTold = vi.fn();
    const { show } = await openFeed({ summarize_project: summary.run, summary_failure: () => failure }, { onRunTold });
    await press("Сводка");
    show({ root: OTHER });
    await settle();

    /* The app keeps the failure before the command answers. */
    failure = UNAVAILABLE;
    show({ root: ROOT });
    await settle();
    await act(async () => summary.refuse(UNAVAILABLE));

    expect(onRunTold).toHaveBeenCalledTimes(1);
  });

  it("keeps it for the run's own project, told once that one is shown", async () => {
    await openFeed({ summarize_project: never });
    await press("Сводка");

    const failure = ({ root }: Record<string, unknown>) => (root === ROOT ? UNAVAILABLE : null);
    const { show, onRunTold } = await reload({ summary_failure: failure }, { root: OTHER });
    expectNoNotice("Сводка");
    expect(onRunTold).not.toHaveBeenCalled();

    show({ root: ROOT });
    await settle();

    expect(onRunTold).toHaveBeenCalledTimes(1);
  });
});

describe("runs of two project folders", () => {
  it("keeps a run in its own folder: another one is free, refuses on its own, and the run is there on the way back", async () => {
    const analysis = hanging<SavedReport>();
    const { show } = await openFeed({
      analyze: ({ root }) => {
        if (root === OTHER) throw BUSY;
        return analysis.run();
      },
    });
    await press("Сверка");

    show({ root: OTHER });
    await settle();
    expect(creating()).toBeNull();
    await press("Сверка");
    expect(within(notice("Сверка")).getByRole("alert")).toHaveTextContent(BUSY.message);

    show({ root: ROOT });
    await settle();
    expectNoNotice("Сверка");
    expect(creating()).toHaveTextContent("Сверка");
    await analysis.end(REPORT);
    expect(creating()).toBeNull();
  });

  it("tells on the way back why a summary failed while another folder was open", async () => {
    const summary = hanging<ProjectSummary>();
    const { show } = await openFeed({ summarize_project: summary.run });
    await press("Сводка");

    show({ root: OTHER });
    await settle();
    await act(async () => summary.refuse({ kind: "provider", message: "Блокнот недоступен" }));
    expectNoNotice("Сводка");
    show({ root: ROOT });
    await settle();

    expect(within(notice("Сводка")).getByRole("alert")).toHaveTextContent("Блокнот недоступен");
  });
});
