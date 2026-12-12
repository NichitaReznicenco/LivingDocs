import { fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { mockConvertFileSrc } from "@tauri-apps/api/mocks";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { VideoPlayer } from "./VideoPlayer";

const PATH = "C:\\data\\media\\video-2026-12-10-130500.mp4";

/** jsdom has no media playback: play and pause only tell their events, as a real element does once it obeys. */
function stubPlayback() {
  const play = vi.spyOn(HTMLMediaElement.prototype, "play").mockImplementation(function (this: HTMLMediaElement) {
    this.dispatchEvent(new Event("play"));
    return Promise.resolve();
  });
  const pause = vi.spyOn(HTMLMediaElement.prototype, "pause").mockImplementation(function (this: HTMLMediaElement) {
    this.dispatchEvent(new Event("pause"));
  });
  return { play, pause };
}

function renderPlayer(props: Partial<Parameters<typeof VideoPlayer>[0]> = {}) {
  return render(<VideoPlayer path={PATH} when="сегодня 13:05" onClose={() => {}} onFailed={() => {}} {...props} />);
}

function videoOf(dialog: HTMLElement): HTMLVideoElement {
  const video = dialog.querySelector("video");
  if (video === null) throw new Error("no <video> in the player");
  return video;
}

beforeEach(() => {
  vi.restoreAllMocks();
  mockConvertFileSrc("windows");
});

afterEach(() => {
  Reflect.deleteProperty(Element.prototype, "requestFullscreen");
});

describe("VideoPlayer", () => {
  it("opens paused with ▶ over the frame; a click on the frame plays, another pauses (С5к)", async () => {
    const { play, pause } = stubPlayback();
    const user = userEvent.setup();
    renderPlayer();

    const dialog = screen.getByRole("dialog", { name: "Видео" });
    expect(within(dialog).getByText(/Видео · сегодня 13:05 ·/)).toBeInTheDocument();
    expect(within(dialog).getByText("video-2026-12-10-130500.mp4")).toBeInTheDocument();
    const video = videoOf(dialog);
    expect(video.getAttribute("src")).toContain("video-2026-12-10-130500.mp4");
    expect(video).not.toHaveAttribute("controls");

    const [frame, playButton] = within(dialog).getAllByRole("button", {
      name: "Играть",
    });
    expect(playButton).toBeInTheDocument();
    expect(frame).toHaveFocus();
    expect(dialog.querySelector(".video-paused")).not.toBeNull();

    await user.click(frame);
    expect(play).toHaveBeenCalledTimes(1);
    expect(dialog.querySelector(".video-paused")).toBeNull();
    expect(within(dialog).getAllByRole("button", { name: "Пауза" })).toHaveLength(2);

    await user.click(within(dialog).getAllByRole("button", { name: "Пауза" })[0]);
    expect(pause).toHaveBeenCalledTimes(1);
    expect(dialog.querySelector(".video-paused")).not.toBeNull();
  });

  it("turns the speed round 1× → 1,25× → 1,5× → 2× → 1×, and the video plays at it (С5к)", async () => {
    stubPlayback();
    const user = userEvent.setup();
    renderPlayer();
    const dialog = screen.getByRole("dialog", { name: "Видео" });
    const video = videoOf(dialog);
    const speed = within(dialog).getByRole("button", { name: "Скорость" });

    const seen: [string, number][] = [[speed.textContent ?? "", video.playbackRate]];
    for (let turn = 0; turn < 4; turn += 1) {
      await user.click(speed);
      seen.push([speed.textContent ?? "", video.playbackRate]);
    }

    expect(seen).toEqual([
      ["1×", 1],
      ["1,25×", 1.25],
      ["1,5×", 1.5],
      ["2×", 2],
      ["1×", 1],
    ]);
  });

  it("keeps the time and the slider with the playback; the slider moves the playback (С5к)", () => {
    stubPlayback();
    renderPlayer();
    const dialog = screen.getByRole("dialog", { name: "Видео" });
    const video = videoOf(dialog);
    const slider = within(dialog).getByRole("slider", { name: "Позиция" });

    Object.defineProperty(video, "duration", {
      configurable: true,
      value: 168,
    });
    fireEvent(video, new Event("loadedmetadata"));
    video.currentTime = 42;
    fireEvent(video, new Event("timeupdate"));

    expect(within(dialog).getByText("0:42 / 2:48")).toBeInTheDocument();
    expect(slider).toHaveValue("42");

    fireEvent.change(slider, { target: { value: "100" } });
    expect(video.currentTime).toBe(100);
    expect(within(dialog).getByText("1:40 / 2:48")).toBeInTheDocument();
  });

  it("steps 5 s on ← → even while the length is unknown or endless (С5к)", async () => {
    stubPlayback();
    const user = userEvent.setup();
    renderPlayer();
    const video = videoOf(screen.getByRole("dialog", { name: "Видео" }));

    video.currentTime = 3;
    await user.keyboard("{ArrowRight}");
    expect(video.currentTime).toBe(8);

    Object.defineProperty(video, "duration", { configurable: true, value: Infinity });
    fireEvent(video, new Event("durationchange"));
    await user.keyboard("{ArrowRight}");
    expect(video.currentTime).toBe(13);
  });

  it("leaves Space to a focused control button, and does not repeat it while held (С5к)", async () => {
    const { play, pause } = stubPlayback();
    const onClose = vi.fn();
    const user = userEvent.setup();
    renderPlayer({ onClose });
    const dialog = screen.getByRole("dialog", { name: "Видео" });
    const speed = within(dialog).getByRole("button", { name: "Скорость" });

    speed.focus();
    await user.keyboard(" ");
    expect(speed).toHaveTextContent("1,25×");
    expect(play).not.toHaveBeenCalled();

    within(dialog).getByRole("slider", { name: "Позиция" }).focus();
    await user.keyboard(" ");
    expect(play).toHaveBeenCalledTimes(1);
    fireEvent.keyDown(document.activeElement as Element, { key: " ", repeat: true });
    expect(pause).not.toHaveBeenCalled();

    within(dialog).getByRole("button", { name: "Закрыть" }).focus();
    await user.keyboard(" ");
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("pauses on Space, steps 5 s on ← →, closes on Escape (С5к)", async () => {
    const { play, pause } = stubPlayback();
    const onClose = vi.fn();
    const user = userEvent.setup();
    renderPlayer({ onClose });
    const dialog = screen.getByRole("dialog", { name: "Видео" });
    const video = videoOf(dialog);
    Object.defineProperty(video, "duration", {
      configurable: true,
      value: 168,
    });
    fireEvent(video, new Event("loadedmetadata"));

    await user.keyboard(" ");
    expect(play).toHaveBeenCalledTimes(1);
    await user.keyboard(" ");
    expect(pause).toHaveBeenCalledTimes(1);

    video.currentTime = 3;
    await user.keyboard("{ArrowRight}");
    expect(video.currentTime).toBe(8);
    await user.keyboard("{ArrowLeft}{ArrowLeft}");
    expect(video.currentTime).toBe(0);
    expect(within(dialog).getByText("0:00 / 2:48")).toBeInTheDocument();

    expect(onClose).not.toHaveBeenCalled();
    await user.keyboard("{Escape}");
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("goes full screen with the frame and its controls together (С5к)", async () => {
    stubPlayback();
    const requested: Element[] = [];
    Element.prototype.requestFullscreen = function (this: Element) {
      requested.push(this);
      return Promise.resolve();
    };
    const user = userEvent.setup();
    renderPlayer();
    const dialog = screen.getByRole("dialog", { name: "Видео" });

    await user.click(within(dialog).getByRole("button", { name: "Во весь экран" }));

    expect(requested).toHaveLength(1);
    expect(requested[0]).toContainElement(videoOf(dialog));
    expect(requested[0]).toContainElement(within(dialog).getByRole("slider", { name: "Позиция" }));
    expect(requested[0]).not.toContainElement(within(dialog).getByRole("button", { name: "Закрыть" }));
  });

  it("asks once whether the file is still there when it cannot be read, and tells the verdict it is given (С5и)", () => {
    stubPlayback();
    const onFailed = vi.fn();
    const { rerender } = renderPlayer({ onFailed });
    const dialog = screen.getByRole("dialog", { name: "Видео" });

    fireEvent.error(videoOf(dialog));

    expect(onFailed).toHaveBeenCalledTimes(1);
    expect(within(dialog).getByText("Проверяю файл…")).toBeInTheDocument();
    expect(within(dialog).queryByRole("slider")).not.toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: "Закрыть" })).toHaveFocus();

    rerender(<VideoPlayer path={PATH} when="сегодня 13:05" onClose={() => {}} onFailed={onFailed} verdict="missing" />);
    expect(within(dialog).getByText("Файл не найден")).toBeInTheDocument();

    rerender(<VideoPlayer path={PATH} when="сегодня 13:05" onClose={() => {}} onFailed={onFailed} verdict="unplayable" />);
    expect(within(dialog).getByText("Не удалось воспроизвести видео")).toBeInTheDocument();
    expect(within(dialog).queryByText("Файл не найден")).not.toBeInTheDocument();
  });
});
