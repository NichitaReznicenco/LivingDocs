import { act, fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { mockIPC } from "@tauri-apps/api/mocks";
import { afterEach, describe, expect, it, vi } from "vitest";

import type { CommandError, InfographicImage } from "./api";
import { InfographicPanel } from "./InfographicPanel";

type GenerateHandler = () => InfographicImage | Promise<InfographicImage>;

function mockMedia(onGenerate: GenerateHandler, supported = true) {
  const calls: Array<{ cmd: string; args: unknown }> = [];
  mockIPC((cmd, args) => {
    calls.push({ cmd, args });
    if (cmd === "media_supported") return supported;
    if (cmd === "infographic") return onGenerate();
    throw new Error(`unexpected command ${cmd}`);
  });
  return calls;
}

const image: InfographicImage = {
  path: "C:\\Users\\me\\AppData\\Roaming\\dev.livingdocs.desktop\\media\\fake\\ab12\\infographic.png",
  data_url: "data:image/png;base64,iVBORw0KGgo=",
};

const rateLimited: CommandError = {
  kind: "provider",
  message: "Блокнот недоступен: Gemini Notebook исчерпал лимит генерации. Попробуйте снова через несколько часов",
};

const generateButton = () => screen.findByRole("button", { name: "Инфографика" });

function renderPanel(root = "D:\\LivingDocs") {
  render(<InfographicPanel root={root} provider="fake" />);
}

afterEach(() => {
  vi.useRealTimers();
});

describe("InfographicPanel", () => {
  it("shows that generation is running, then the image and where it was saved", async () => {
    let release: (done: InfographicImage) => void = () => {};
    const calls = mockMedia(() => new Promise((resolve) => (release = resolve)));
    const user = userEvent.setup();
    renderPanel();

    await user.click(await generateButton());

    expect(await screen.findByRole("status")).toHaveTextContent("Инфографика генерируется");
    expect(await generateButton()).toBeDisabled();
    expect(calls).toContainEqual({ cmd: "infographic", args: { root: "D:\\LivingDocs" } });

    release(image);

    const shown = await screen.findByRole("img", { name: "Инфографика проекта LivingDocs" });
    expect(shown).toHaveAttribute("src", image.data_url);
    expect(screen.getByText(`Сохранено: ${image.path}`)).toBeInTheDocument();
    expect(await generateButton()).toBeEnabled();
  });

  it("counts the minutes and seconds the generation has been running", async () => {
    vi.useFakeTimers();
    mockMedia(() => new Promise(() => {}));
    renderPanel();
    await act(async () => {});

    fireEvent.click(screen.getByRole("button", { name: "Инфографика" }));
    await act(async () => {
      vi.advanceTimersByTime(65_000);
    });

    expect(screen.getByRole("status")).toHaveTextContent("1:05");
  });

  it("explains a hit generation limit and lets the user try again", async () => {
    mockMedia(() => Promise.reject(rateLimited));
    const user = userEvent.setup();
    renderPanel();

    await user.click(await generateButton());

    expect(await screen.findByRole("alert")).toHaveTextContent("исчерпал лимит генерации");
    expect(await generateButton()).toBeEnabled();
  });

  it("hints to sync first when the project has not been synced", async () => {
    const notSynced: CommandError = {
      kind: "not_synced",
      message: "Проект ещё не синхронизирован — сначала нажмите «Синхронизировать»",
    };
    mockMedia(() => Promise.reject(notSynced));
    const user = userEvent.setup();
    renderPanel();

    await user.click(await generateButton());

    expect(await screen.findByRole("status")).toHaveTextContent("сначала нажмите «Синхронизировать»");
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("hides the button when the provider cannot generate media", async () => {
    const calls = mockMedia(() => image, false);
    renderPanel();

    await vi.waitFor(() => expect(calls.some((call) => call.cmd === "media_supported")).toBe(true));
    await act(async () => {});

    expect(screen.queryByRole("button", { name: "Инфографика" })).not.toBeInTheDocument();
  });

  it("shows the image only while its project folder is typed", async () => {
    mockMedia(() => image);
    const user = userEvent.setup();
    const { rerender } = render(<InfographicPanel root={"D:\\LivingDocs"} provider="fake" />);
    await user.click(await generateButton());
    expect(await screen.findByRole("img")).toBeInTheDocument();

    rerender(<InfographicPanel root={"D:\\Other"} provider="fake" />);
    expect(screen.queryByRole("img")).not.toBeInTheDocument();
    expect(screen.queryByText(/Сохранено/)).not.toBeInTheDocument();

    rerender(<InfographicPanel root={"D:\\LivingDocs"} provider="fake" />);
    expect(screen.getByRole("img", { name: "Инфографика проекта LivingDocs" })).toBeInTheDocument();
  });

  it("keeps the previous image when a later run fails", async () => {
    let runs = 0;
    mockMedia(() => (++runs === 1 ? image : Promise.reject(rateLimited)));
    const user = userEvent.setup();
    renderPanel();
    await user.click(await generateButton());
    expect(await screen.findByRole("img")).toBeInTheDocument();

    await user.click(await generateButton());

    expect(await screen.findByRole("alert")).toHaveTextContent("исчерпал лимит генерации");
    expect(screen.getByRole("img")).toHaveAttribute("src", image.data_url);
  });

  it("cannot be started without a project folder", async () => {
    mockMedia(() => image);
    renderPanel("  ");

    expect(await generateButton()).toBeDisabled();
  });
});
