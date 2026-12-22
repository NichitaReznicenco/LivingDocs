import { act, render, renderHook, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";

import { Shell } from "./Shell";
import { FAKE_SETTINGS, callsOf, mockColorScheme, mockWindow } from "./test-backend";
import { useVisibleTheme } from "./theme";

const shownTheme = () => document.documentElement.dataset.theme;

describe("theme", () => {
  const original = window.matchMedia;

  afterEach(() => {
    window.matchMedia = original;
    delete document.documentElement.dataset.theme;
    localStorage.clear();
  });

  it("puts a chosen theme on the document root", () => {
    mockColorScheme(true);
    const { rerender } = renderHook(({ theme }) => useVisibleTheme(theme), {
      initialProps: { theme: "light" as const as "light" | "dark" },
    });
    expect(shownTheme()).toBe("light");

    rerender({ theme: "dark" });

    expect(shownTheme()).toBe("dark");
  });

  it("follows the system's colour scheme for «system», also when it changes", () => {
    const scheme = mockColorScheme(false);
    const { result } = renderHook(() => useVisibleTheme("system"));
    expect(result.current).toBe("light");
    expect(shownTheme()).toBe("light");

    act(() => scheme.set(true));

    expect(result.current).toBe("dark");
    expect(shownTheme()).toBe("dark");
  });

  it("follows the system until settings arrive", () => {
    mockColorScheme(true);

    renderHook(() => useVisibleTheme(null));

    expect(shownTheme()).toBe("dark");
  });

  it("takes the saved theme on start and changes it in the profile, without a switch beside it", async () => {
    mockColorScheme(false);
    const calls = mockWindow({ get_settings: () => ({ ...FAKE_SETTINGS, theme: "dark" }) });
    const user = userEvent.setup();
    render(<Shell />);
    await waitFor(() => expect(shownTheme()).toBe("dark"));
    expect(screen.queryByRole("button", { name: /тема$/ })).toBeNull();

    await user.click(screen.getByRole("button", { name: "Профиль и настройки" }));
    await user.click(screen.getByRole("radio", { name: "Светлая" }));

    await waitFor(() => expect(shownTheme()).toBe("light"));
    expect(callsOf(calls, "save_settings")).toEqual([{ settings: { ...FAKE_SETTINGS, theme: "light" } }]);
    expect(screen.getByRole("radio", { name: "Светлая" })).toBeChecked();
  });
});
