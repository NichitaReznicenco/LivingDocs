import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { ChatEntry } from "./api";
import { ChatList } from "./ChatList";
import { PROJECT, callsOf, mockWindow } from "./test-backend";

const chat = (id: string, title: string, last_at: string, archived = false): ChatEntry => ({
  id,
  title,
  created_at: last_at,
  last_at,
  archived,
});

const TODAY = chat("1", "Почему ядро на Rust?", "2026-12-09T10:00:00");
const YESTERDAY = chat("2", "Что такое манифест?", "2026-12-08T15:30:00");
const EARLIER = chat("3", "Как устроен пакет", "2026-12-07T09:15:00");
const ARCHIVED = chat("4", "Старый разговор", "2026-11-20T09:15:00", true);

type Spies = { onOpen: (id: string) => void; onChanged: () => void; onDeleted: (id: string) => void };

function spies(): Spies {
  return { onOpen: vi.fn(), onChanged: vi.fn(), onDeleted: vi.fn() };
}

function renderList(props: Partial<Spies> & { openId?: string | null } = {}) {
  const handlers = { ...spies(), ...props };
  const user = userEvent.setup();
  render(<ChatList root={PROJECT} openId={props.openId ?? null} refresh={0} {...handlers} />);
  return { user, ...handlers };
}

function listing(active: ChatEntry[], archived: ChatEntry[] = []) {
  return ({ text, archived: wantsArchive }: Record<string, unknown>) =>
    (wantsArchive ? archived : active).filter((entry) => String(text) === "" || entry.title.includes(String(text)));
}

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(new Date("2026-12-09T12:00:00"));
});

afterEach(() => {
  vi.useRealTimers();
});

describe("ChatList", () => {
  it("groups the active chats by the day of their last message", async () => {
    const calls = mockWindow({ chats: listing([TODAY, YESTERDAY, EARLIER]) });
    renderList();

    const today = await screen.findByRole("group", { name: "Сегодня" });
    expect(within(today).getByRole("button", { name: "Почему ядро на Rust?" })).toBeInTheDocument();
    expect(within(screen.getByRole("group", { name: "Вчера" })).getByRole("button", { name: "Что такое манифест?" })).toBeInTheDocument();
    expect(within(screen.getByRole("group", { name: "7 декабря" })).getByRole("button", { name: "Как устроен пакет" })).toBeInTheDocument();
    expect(callsOf(calls, "chats")).toEqual([{ root: PROJECT, text: "", archived: false }]);
  });

  it("marks the open chat as current and opens another one on a click", async () => {
    mockWindow({ chats: listing([TODAY, YESTERDAY]) });
    const { user, onOpen } = renderList({ openId: "1" });

    expect(await screen.findByRole("button", { name: "Почему ядро на Rust?" })).toHaveAttribute("aria-current", "true");
    expect(screen.getByRole("button", { name: "Что такое манифест?" })).not.toHaveAttribute("aria-current");

    await user.click(screen.getByRole("button", { name: "Что такое манифест?" }));

    expect(onOpen).toHaveBeenCalledWith("2");
  });

  it("searches by name and text: the typed text goes to the backend after a pause", async () => {
    const calls = mockWindow({ chats: listing([TODAY, YESTERDAY]) });
    const { user } = renderList();
    await screen.findByRole("button", { name: "Почему ядро на Rust?" });

    await user.type(screen.getByRole("searchbox", { name: "Поиск по чатам" }), "манифест");

    await waitFor(() => expect(callsOf(calls, "chats")).toContainEqual({ root: PROJECT, text: "манифест", archived: false }));
    await waitFor(() => expect(screen.queryByRole("button", { name: "Почему ядро на Rust?" })).not.toBeInTheDocument());
    expect(screen.getByRole("button", { name: "Что такое манифест?" })).toBeInTheDocument();
    expect(callsOf(calls, "chats").filter((args) => (args as { text: string }).text !== "")).toHaveLength(1);
  });

  it("shows the archived chats under «Архив» and brings one back with «Вернуть»", async () => {
    const calls = mockWindow({ chats: listing([TODAY], [ARCHIVED]) });
    const { user, onChanged } = renderList();
    await screen.findByRole("button", { name: "Почему ядро на Rust?" });

    await user.click(screen.getByRole("radio", { name: "Архив" }));

    expect(await screen.findByRole("button", { name: "Старый разговор" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Почему ядро на Rust?" })).not.toBeInTheDocument();
    expect(callsOf(calls, "chats")).toContainEqual({ root: PROJECT, text: "", archived: true });
    expect(screen.queryByRole("button", { name: "В архив «Старый разговор»" })).not.toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Вернуть «Старый разговор»" }));

    await waitFor(() => expect(callsOf(calls, "archive_chat")).toEqual([{ root: PROJECT, chat: "4", archived: false }]));
    expect(onChanged).toHaveBeenCalled();
  });

  it("moves an active chat to the archive", async () => {
    const calls = mockWindow({ chats: listing([TODAY]) });
    const { user, onChanged } = renderList();

    await user.click(await screen.findByRole("button", { name: "В архив «Почему ядро на Rust?»" }));

    await waitFor(() => expect(callsOf(calls, "archive_chat")).toEqual([{ root: PROJECT, chat: "1", archived: true }]));
    expect(onChanged).toHaveBeenCalled();
  });

  it("renames a chat in place on a double click: Enter saves, Escape cancels", async () => {
    const calls = mockWindow({ chats: listing([TODAY]) });
    const { user, onChanged } = renderList();

    await user.dblClick(await screen.findByRole("button", { name: "Почему ядро на Rust?" }));
    const field = screen.getByRole("textbox", { name: "Название чата" });
    expect(field).toHaveValue("Почему ядро на Rust?");
    await user.clear(field);
    await user.type(field, "Выбор языка{Enter}");

    await waitFor(() => expect(callsOf(calls, "rename_chat")).toEqual([{ root: PROJECT, chat: "1", title: "Выбор языка" }]));
    expect(onChanged).toHaveBeenCalled();
    expect(screen.queryByRole("textbox", { name: "Название чата" })).not.toBeInTheDocument();

    await user.dblClick(await screen.findByRole("button", { name: "Почему ядро на Rust?" }));
    await user.type(screen.getByRole("textbox", { name: "Название чата" }), " лишнее{Escape}");

    expect(screen.queryByRole("textbox", { name: "Название чата" })).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Почему ядро на Rust?" })).toBeInTheDocument();
    expect(callsOf(calls, "rename_chat")).toHaveLength(1);
  });

  it("deletes a chat only after «Вы точно уверены?»", async () => {
    const calls = mockWindow({ chats: listing([TODAY, YESTERDAY]) });
    const { user, onDeleted } = renderList();

    await user.click(await screen.findByRole("button", { name: "Удалить «Почему ядро на Rust?»" }));
    const dialog = screen.getByRole("alertdialog", { name: "Вы точно уверены?" });
    expect(dialog).toHaveTextContent("«Почему ядро на Rust?»");
    await user.click(within(dialog).getByRole("button", { name: "Отмена" }));

    expect(callsOf(calls, "delete_chat")).toEqual([]);
    expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Удалить «Почему ядро на Rust?»" }));
    await user.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Удалить" }));

    await waitFor(() => expect(callsOf(calls, "delete_chat")).toEqual([{ root: PROJECT, chat: "1" }]));
    expect(onDeleted).toHaveBeenCalledWith("1");
    expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument();
  });

  it("creates a chat with «Новый чат» and opens it", async () => {
    const created = chat("9", "Новый чат", "2026-12-09T11:59:00");
    const calls = mockWindow({ chats: listing([TODAY]), create_chat: () => created });
    const { user, onOpen, onChanged } = renderList();

    await user.click(await screen.findByRole("button", { name: "Новый чат" }));

    await waitFor(() => expect(callsOf(calls, "create_chat")).toEqual([{ root: PROJECT }]));
    await waitFor(() => expect(onOpen).toHaveBeenCalledWith("9"));
    expect(onChanged).toHaveBeenCalled();
  });

  it("says so when nothing is found", async () => {
    mockWindow({ chats: listing([]) });
    renderList();

    expect(await screen.findByText("Чатов пока нет")).toBeInTheDocument();
  });
});
