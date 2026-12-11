import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import type { Settings } from "./api";
import { Reopened, Startup } from "./Startup";
import { callsOf, mockWindow } from "./test-backend";

const SIGNED_IN = { state: "signed_in", email: "me@example.com" };
const NOT_FOUND = "программа notebooklm не найдена (Z:\\nowhere\\notebooklm.exe). Установите её";

/** A login step the test resolves when it wants, to look at the screen while the step runs. */
function pending<T>() {
  let resolve: (value: T) => void = () => {};
  const promise = new Promise<T>((done) => (resolve = done));
  return { promise, resolve };
}

function renderStartup(provider: Settings["provider"] | null, reopened: Reopened = null) {
  const onDone = vi.fn();
  const view = render(<Startup provider={provider} reopened={reopened} onDone={onDone} />);
  return { onDone, user: userEvent.setup(), ...view };
}

describe("Startup", () => {
  it("loads the app until the settings tell the provider", () => {
    mockWindow();
    renderStartup(null);

    expect(screen.getByText("Загружаю приложение…")).toBeInTheDocument();
  });

  it("skips the login for the fake provider without asking the app", async () => {
    const calls = mockWindow();
    const { onDone } = renderStartup("fake");

    await waitFor(() => expect(onDone).toHaveBeenCalledWith("not_needed"));
    expect(callsOf(calls, "check_login")).toEqual([]);
  });

  it("checks the login and lets a live one through", async () => {
    const check = pending<unknown>();
    mockWindow({ check_login: () => check.promise });
    const { onDone } = renderStartup("notebooklm");

    expect(await screen.findByText("Проверяю вход в Gemini Notebook…")).toBeInTheDocument();
    check.resolve(SIGNED_IN);
    await waitFor(() => expect(onDone).toHaveBeenCalledWith("signed_in"));
  });

  it("reconnects an expired session on its own", async () => {
    const restore = pending<unknown>();
    const calls = mockWindow({ check_login: () => ({ state: "expired" }), restore_login: () => restore.promise });
    const { onDone } = renderStartup("notebooklm");

    expect(await screen.findByText("Сессия истекла — переподключаюсь…")).toBeInTheDocument();
    restore.resolve({ state: "restored" });
    await waitFor(() => expect(onDone).toHaveBeenCalledWith("signed_in"));
    expect(callsOf(calls, "restore_login")).toHaveLength(1);
  });

  it("offers a browser login when the Google session expired too", async () => {
    mockWindow({ check_login: () => ({ state: "expired" }), restore_login: () => ({ state: "google_signed_out" }) });
    const { onDone } = renderStartup("notebooklm");

    expect(await screen.findByText("Не удалось переподключиться")).toBeInTheDocument();
    expect(screen.getByText("Сессия Google тоже истекла — войдите заново")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Войти в браузере" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Продолжить без блокнота" })).toBeInTheDocument();
    expect(onDone).not.toHaveBeenCalled();
  });

  it("logs in through the browser and lets the window open", async () => {
    const attempt = pending<unknown>();
    const calls = mockWindow({
      check_login: () => ({ state: "expired" }),
      restore_login: () => ({ state: "google_signed_out" }),
      log_in_notebook: () => attempt.promise,
    });
    const { onDone, user } = renderStartup("notebooklm");

    await user.click(await screen.findByRole("button", { name: "Войти в браузере" }));
    expect(screen.getByText("Войдите в открывшемся окне Chrome…")).toBeInTheDocument();
    attempt.resolve({ state: "done" });

    await waitFor(() => expect(onDone).toHaveBeenCalledWith("signed_in"));
    expect(callsOf(calls, "log_in_notebook")).toHaveLength(1);
  });

  it("offers both buttons again when the browser login was not done", async () => {
    mockWindow({
      check_login: () => ({ state: "expired" }),
      restore_login: () => ({ state: "google_signed_out" }),
      log_in_notebook: () => ({ state: "not_done", reason: "Error: Browser closed before login was detected" }),
    });
    const { onDone, user } = renderStartup("notebooklm");

    await user.click(await screen.findByRole("button", { name: "Войти в браузере" }));

    expect(await screen.findByText("Error: Browser closed before login was detected")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Войти в браузере" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Продолжить без блокнота" })).toBeInTheDocument();
    expect(onDone).not.toHaveBeenCalled();
  });

  it("goes on without the notebook when asked", async () => {
    mockWindow({ check_login: () => ({ state: "expired" }), restore_login: () => ({ state: "google_signed_out" }) });
    const { onDone, user } = renderStartup("notebooklm");

    await user.click(await screen.findByRole("button", { name: "Продолжить без блокнота" }));

    expect(onDone).toHaveBeenCalledWith("expired");
  });

  it("names the install command when there is no browser to reconnect with", async () => {
    mockWindow({ check_login: () => ({ state: "expired" }), restore_login: () => ({ state: "no_browser" }) });
    renderStartup("notebooklm");

    expect(await screen.findByText(/Нет браузера для переподключения/)).toBeInTheDocument();
    expect(screen.getByText("playwright install chromium-headless-shell")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Войти в браузере" })).toBeInTheDocument();
  });

  it("says the login is not checked without network and opens the window", async () => {
    mockWindow({ check_login: () => ({ state: "offline", reason: "Token fetch failed: All connection attempts failed" }) });
    const { onDone } = renderStartup("notebooklm");

    expect(await screen.findByText("Нет связи — вход не проверен")).toBeInTheDocument();
    await waitFor(() => expect(onDone).toHaveBeenCalledWith("offline"), { timeout: 3000 });
  });

  it("offers only to go on when there is no notebooklm to log in with", async () => {
    mockWindow({ check_login: () => ({ state: "not_installed", reason: NOT_FOUND }) });
    const { onDone, user } = renderStartup("notebooklm");

    expect(await screen.findByText("Не удалось проверить вход")).toBeInTheDocument();
    expect(screen.getByText(NOT_FOUND)).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Войти в браузере" })).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Продолжить без блокнота" }));

    expect(onDone).toHaveBeenCalledWith("not_installed");
  });

  it("still offers the browser login when the check itself failed", async () => {
    mockWindow({ check_login: () => ({ state: "failed", reason: "notebooklm не ответил за 30 с" }) });
    const { onDone, user } = renderStartup("notebooklm");

    expect(await screen.findByText("Не удалось проверить вход")).toBeInTheDocument();
    expect(screen.getByText("notebooklm не ответил за 30 с")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Войти в браузере" })).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Продолжить без блокнота" }));

    expect(onDone).toHaveBeenCalledWith("unchecked");
  });

  it("reopened from the window, starts at the login buttons without checking", async () => {
    const calls = mockWindow();
    renderStartup("notebooklm", "expired");

    expect(await screen.findByText("Вход в Gemini Notebook истёк")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Войти в браузере" })).toBeInTheDocument();
    expect(callsOf(calls, "check_login")).toEqual([]);
  });

  it("reopened after a failed check, says the login is not checked", async () => {
    mockWindow();
    renderStartup("notebooklm", "unchecked");

    expect(await screen.findByText("Вход в Gemini Notebook не проверен")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Войти в браузере" })).toBeInTheDocument();
  });
});
