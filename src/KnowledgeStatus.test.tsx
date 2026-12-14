import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import type { KnowledgeStatus as Status, SyncSummary } from "./api";
import { KnowledgeStatus } from "./KnowledgeStatus";

const summary = (packages: SyncSummary["packages"]): SyncSummary => ({ project: "LivingDocs", packages });

const fresh = (packages: SyncSummary["packages"]): Status => ({
  state: "fresh",
  summary: summary(packages),
  error: null,
  finished_at: "2026-12-09T10:41:00+02:00",
});

function renderStatus(status: Status | null) {
  const onAllow = vi.fn();
  const onLayers = vi.fn();
  render(<KnowledgeStatus status={status} onAllow={onAllow} onLogin={vi.fn()} onLayers={onLayers} />);
  return { onAllow, onLayers, user: userEvent.setup() };
}

async function openPanel(status: Status) {
  const rendered = renderStatus(status);
  await rendered.user.click(screen.getByRole("button", { name: /знания/i }));
  return { ...rendered, panel: screen.getByRole("dialog", { name: "Синхронизация знаний" }) };
}

describe("KnowledgeStatus", () => {
  it.each([
    ["fresh", "Знания актуальны"],
    ["marking", "Размечаю слои…"],
    ["syncing", "Обновляю знания…"],
    ["failed", "Знания не обновились"],
    ["idle", "Знания ещё не отправлены"],
    ["not_sent", "Знания не отправляются — разрешить"],
  ] as const)("says %s as «%s»", (state, text) => {
    renderStatus({ state, summary: null, error: null, finished_at: null });

    expect(screen.getByRole("button", { name: text })).toBeInTheDocument();
  });

  it("says nothing is sent yet while the status is unknown", () => {
    renderStatus(null);

    expect(screen.getByRole("button", { name: "Знания ещё не отправлены" })).toBeInTheDocument();
  });

  it("tells how many files each layer got once the layers are marked", () => {
    renderStatus({ ...fresh([]), layers: { state: "marked", client: 3, docs: 12, code: 40 } });

    expect(screen.getByText("Заказчик: 3, техдок: 12, код: 40")).toBeInTheDocument();
  });

  it.each([
    ["not marked in this opening", undefined],
    ["waiting for the consent", { state: "needs_consent" }],
    ["not marked", { state: "not_marked", reason: "Claude Code не ответил вовремя" }],
  ] as const)("tells no layer counts while the layers are %s", (_, layers) => {
    renderStatus({ ...fresh([]), layers });

    expect(screen.queryByText(/Заказчик:/)).not.toBeInTheDocument();
  });

  it("names how many files wait for a layer and leads to the layers", async () => {
    const reason = "Claude Code не ответил вовремя";
    const { onLayers, user } = renderStatus({ ...fresh([]), layers: { state: "not_marked", reason }, unmarked_files: 3 });

    await user.click(screen.getByRole("button", { name: "Не размечено файлов: 3" }));

    expect(onLayers).toHaveBeenCalledTimes(1);
  });

  it("opens the project settings instead of a panel when nothing is sent", async () => {
    const { onAllow, user } = renderStatus({ state: "not_sent", summary: null, error: null, finished_at: null });

    await user.click(screen.getByRole("button", { name: "Знания не отправляются — разрешить" }));

    expect(onAllow).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("shows when the last sync finished and counts changed and unchanged packages", async () => {
    const { panel } = await openPanel(
      fresh([
        { name: "Обзор проекта", kind: "docs", status: "unchanged", source_id: "s1" },
        { name: "Глоссарий домена", kind: "docs", status: "unchanged", source_id: "s2" },
        { name: "Архитектурные решения", kind: "docs", status: "replaced", source_id: "s9" },
      ]),
    );

    expect(within(panel).getByText(/Последняя синхронизация: \d{2}:\d{2}/)).toBeInTheDocument();
    expect(within(panel).getByText("изменено 1, без изменений 2")).toBeInTheDocument();
    expect(within(panel).queryByRole("list", { name: "Требуют внимания" })).not.toBeInTheDocument();
  });

  it("names removed, skipped and failed packages with their reasons and kinds", async () => {
    const { panel } = await openPanel(
      fresh([
        { name: "Спеки и тикеты", kind: "docs", status: "removed", reason: "пакета больше нет" },
        { name: "Документация заказчика", kind: "client", status: "skipped", reason: "нет docs/client" },
        { name: "Код: src", kind: "code", status: "failed", reason: "не удалось прочитать" },
      ]),
    );

    const [removed, skipped, failed] = within(within(panel).getByRole("list", { name: "Требуют внимания" })).getAllByRole(
      "listitem",
    );
    expect(removed).toHaveTextContent("Спеки и тикеты — удалён: пакета больше нет");
    expect(skipped).toHaveTextContent("Документация заказчика — пропущен: нет docs/client");
    expect(within(skipped).getByText("документация заказчика")).toHaveClass("kind-badge--client");
    expect(failed).toHaveTextContent("Код: src — ошибка: не удалось прочитать");
    expect(within(failed).getByText("код")).toHaveClass("kind-badge--code");
  });

  it("warns of a file a synced package left out, naming it", async () => {
    const { panel } = await openPanel(
      fresh([
        {
          name: "Документация заказчика",
          kind: "client",
          status: "unchanged",
          source_id: "s-1",
          warnings: ["docs/client/originals/scan.pdf — нет текстового слоя, файл пропущен"],
        },
        { name: "Глоссарий домена", kind: "docs", status: "unchanged", source_id: "s-2" },
      ]),
    );

    const attention = within(within(panel).getByRole("list", { name: "Требуют внимания" })).getAllByRole("listitem");
    expect(attention).toHaveLength(1);
    expect(attention[0]).toHaveTextContent(
      "Документация заказчика — предупреждение: docs/client/originals/scan.pdf — нет текстового слоя, файл пропущен",
    );
  });

  it("lists every package with its status in the console", async () => {
    const { panel } = await openPanel(
      fresh([
        { name: "Обзор проекта", kind: "docs", status: "unchanged", source_id: "s1" },
        { name: "Глоссарий домена", kind: "docs", status: "added", source_id: "s2" },
      ]),
    );

    const console = within(panel).getByRole("list", { name: "Консоль" });
    expect(within(console).getAllByRole("listitem").map((item) => item.textContent)).toEqual([
      "Обзор проекта — без изменений",
      "Глоссарий домена — добавлен",
    ]);
  });

  it("shows why the last sync failed, a foreign account hint included, beside the summary before it", async () => {
    const message = "Блокнот принадлежит другому аккаунту: войдите как owner@example.com (notebooklm login)";
    const { panel } = await openPanel({
      state: "failed",
      summary: summary([{ name: "Обзор проекта", kind: "docs", status: "unchanged", source_id: "s1" }]),
      error: { kind: "provider", message },
      finished_at: "2026-12-09T10:41:00+02:00",
    });

    expect(within(panel).getByRole("alert")).toHaveTextContent(message);
    expect(within(panel).getByText("без изменений 1")).toBeInTheDocument();
  });

  it("shows a spinner while it syncs and closes the panel on Escape", async () => {
    const { user, panel } = await openPanel({ state: "syncing", summary: null, error: null, finished_at: null });

    expect(screen.getByRole("button", { name: "Обновляю знания…" }).querySelector(".spin")).not.toBeNull();
    expect(within(panel).getByText("Синхронизаций ещё не было.")).toBeInTheDocument();
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });
});
