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

const createButton = () => screen.findByText("Новый чат", { selector: "button.chats-new" });
const nameField = () => screen.findByRole("textbox", { name: "Название чата" });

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

  it("has no «Активные» / «Архив» switch and asks only for the active chats", async () => {
    const calls = mockWindow({ chats: listing([TODAY], [ARCHIVED]) });
    renderList();

    await screen.findByRole("button", { name: "Почему ядро на Rust?" });

    expect(screen.queryByRole("radio", { name: "Архив" })).not.toBeInTheDocument();
    expect(screen.queryByRole("radio", { name: "Активные" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Старый разговор" })).not.toBeInTheDocument();
    expect(callsOf(calls, "chats").every((args) => (args as { archived: boolean }).archived === false)).toBe(true);
  });

  it("keeps the row's actions behind one «⋯» button that opens a menu of three items", async () => {
    mockWindow({ chats: listing([TODAY, YESTERDAY]) });
    const { user } = renderList();

    const row = (await screen.findByRole("button", { name: "Почему ядро на Rust?" })).closest("li") as HTMLElement;
    expect(screen.queryByRole("button", { name: /^В архив/ })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /^Удалить/ })).not.toBeInTheDocument();
    expect(screen.queryByRole("menu")).not.toBeInTheDocument();

    await user.click(within(row).getByRole("button", { name: "Действия с чатом" }));

    const menu = screen.getByRole("menu", { name: "Действия с чатом" });
    expect(within(menu).getAllByRole("menuitem").map((item) => item.textContent)).toEqual(["Переименовать", "В архив", "Удалить"]);
    expect(within(row).getByRole("button", { name: "Действия с чатом" })).toHaveAttribute("aria-expanded", "true");
  });

  it("closes the menu on Escape, on a click outside and after a choice", async () => {
    mockWindow({ chats: listing([TODAY]) });
    const { user } = renderList();
    const open = async () => user.click(await screen.findByRole("button", { name: "Действия с чатом" }));

    await open();
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("menu")).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Действия с чатом" })).toHaveFocus();

    await open();
    await user.click(screen.getByRole("searchbox", { name: "Поиск по чатам" }));
    expect(screen.queryByRole("menu")).not.toBeInTheDocument();

    await open();
    await user.click(screen.getByRole("menuitem", { name: "В архив" }));
    expect(screen.queryByRole("menu")).not.toBeInTheDocument();
  });

  it("moves through the menu with the arrow keys and picks with Enter", async () => {
    const calls = mockWindow({ chats: listing([TODAY]) });
    const { user } = renderList();

    await user.click(await screen.findByRole("button", { name: "Действия с чатом" }));
    expect(screen.getByRole("menuitem", { name: "Переименовать" })).toHaveFocus();
    await user.keyboard("{ArrowDown}");
    expect(screen.getByRole("menuitem", { name: "В архив" })).toHaveFocus();
    await user.keyboard("{Enter}");

    await waitFor(() => expect(callsOf(calls, "archive_chat")).toEqual([{ root: PROJECT, chat: "1", archived: true }]));
  });

  it("moves an active chat to the archive from the menu", async () => {
    const calls = mockWindow({ chats: listing([TODAY]) });
    const { user, onChanged } = renderList();

    await user.click(await screen.findByRole("button", { name: "Действия с чатом" }));
    await user.click(screen.getByRole("menuitem", { name: "В архив" }));

    await waitFor(() => expect(callsOf(calls, "archive_chat")).toEqual([{ root: PROJECT, chat: "1", archived: true }]));
    expect(onChanged).toHaveBeenCalled();
  });

  it("renames from the menu in the same field as a double click", async () => {
    const calls = mockWindow({ chats: listing([TODAY]) });
    const { user } = renderList();

    await user.click(await screen.findByRole("button", { name: "Действия с чатом" }));
    await user.click(screen.getByRole("menuitem", { name: "Переименовать" }));
    const field = await nameField();
    expect(field).toHaveValue("Почему ядро на Rust?");
    await user.clear(field);
    await user.type(field, "Выбор языка{Enter}");

    await waitFor(() => expect(callsOf(calls, "rename_chat")).toEqual([{ root: PROJECT, chat: "1", title: "Выбор языка" }]));
  });

  it("gives the whole row to the rename field: the «⋯» button is back once it is closed", async () => {
    mockWindow({ chats: listing([TODAY]) });
    const { user } = renderList();
    await user.dblClick(await screen.findByRole("button", { name: "Почему ядро на Rust?" }));

    expect(await nameField()).toHaveFocus();
    expect(screen.queryByRole("button", { name: "Действия с чатом" })).not.toBeInTheDocument();

    await user.keyboard("{Escape}");
    expect(screen.getByRole("button", { name: "Действия с чатом" })).toBeInTheDocument();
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

    await user.dblClick(await screen.findByRole("button", { name: "Выбор языка" }));
    await user.type(screen.getByRole("textbox", { name: "Название чата" }), " лишнее{Escape}");

    expect(screen.queryByRole("textbox", { name: "Название чата" })).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Выбор языка" })).toBeInTheDocument();
    expect(callsOf(calls, "rename_chat")).toHaveLength(1);
  });

  it("deletes a chat only after «Вы точно уверены?»", async () => {
    const calls = mockWindow({ chats: listing([TODAY, YESTERDAY]) });
    const { user, onDeleted } = renderList();
    const deleteFirst = async () => {
      await user.click((await screen.findAllByRole("button", { name: "Действия с чатом" }))[0]);
      await user.click(screen.getByRole("menuitem", { name: "Удалить" }));
    };

    await deleteFirst();
    const dialog = screen.getByRole("alertdialog", { name: "Вы точно уверены?" });
    expect(dialog).toHaveTextContent("«Почему ядро на Rust?»");
    await user.click(within(dialog).getByRole("button", { name: "Отмена" }));

    expect(callsOf(calls, "delete_chat")).toEqual([]);
    expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument();

    await deleteFirst();
    await user.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Удалить" }));

    await waitFor(() => expect(callsOf(calls, "delete_chat")).toEqual([{ root: PROJECT, chat: "1" }]));
    expect(onDeleted).toHaveBeenCalledWith("1");
    expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument();
  });

  it("creates a chat, opens it and offers its name in the rename field, the text selected", async () => {
    const created = chat("9", "Новый чат", "2026-12-09T11:59:00");
    const calls = mockWindow({ chats: listing([TODAY]), create_chat: () => created });
    const { user, onOpen, onChanged } = renderList();

    await user.click(await createButton());

    await waitFor(() => expect(callsOf(calls, "create_chat")).toEqual([{ root: PROJECT }]));
    await waitFor(() => expect(onOpen).toHaveBeenCalledWith("9"));
    expect(onChanged).toHaveBeenCalled();
    const field = await nameField();
    expect(field).toHaveValue("Новый чат");
    expect(field).toHaveFocus();

    await user.keyboard("Выбор языка{Enter}");

    await waitFor(() => expect(callsOf(calls, "rename_chat")).toEqual([{ root: PROJECT, chat: "9", title: "Выбор языка" }]));
    expect(screen.queryByRole("textbox", { name: "Название чата" })).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Выбор языка" })).toBeInTheDocument();
  });

  it("leaves a new chat unnamed on Escape, on Enter with the name untouched and on an empty name", async () => {
    const created = chat("9", "Новый чат", "2026-12-09T11:59:00");
    const calls = mockWindow({ chats: listing([TODAY]), create_chat: () => created });
    const { user } = renderList();

    await user.click(await createButton());
    await nameField();
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("textbox", { name: "Название чата" })).not.toBeInTheDocument();

    await user.click(await createButton());
    await nameField();
    await user.keyboard("{Enter}");
    expect(screen.queryByRole("textbox", { name: "Название чата" })).not.toBeInTheDocument();

    await user.click(await createButton());
    await nameField();
    await user.keyboard("{Backspace}{Enter}");
    expect(screen.queryByRole("textbox", { name: "Название чата" })).not.toBeInTheDocument();

    expect(callsOf(calls, "rename_chat")).toEqual([]);
    expect(screen.getAllByRole("button", { name: "Новый чат" }).some((button) => button.className.includes("chat-list-item"))).toBe(true);
  });

  it("says so when nothing is found", async () => {
    mockWindow({ chats: listing([]) });
    renderList();

    expect(await screen.findByText("Чатов пока нет")).toBeInTheDocument();
  });
});
