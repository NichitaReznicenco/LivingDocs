import { act, fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { emit } from "@tauri-apps/api/event";
import { mockConvertFileSrc, mockIPC } from "@tauri-apps/api/mocks";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { PodcastPlayer } from "./PodcastPlayer";
import { Call, callsOf, stubPlayback } from "./test-backend";

const PATH = "C:\\data\\media\\podcast-2026-12-10-100000.mp3";
const PODCAST = { path: PATH, when: "сегодня 10:00", notebook: "LivingDocs" };
const EIGHTEEN_42 = 1122;

type Props = Parameters<typeof PodcastPlayer>[0];

function renderPlayer(props: Partial<Props> = {}) {
  const all: Props = {
    podcast: PODCAST,
    expanded: true,
    onExpand: () => {},
    onCollapse: () => {},
    onClose: () => {},
    onFailed: () => {},
    ...props,
  };
  const view = render(<PodcastPlayer {...all} />);
  return { ...view, rerenderWith: (more: Partial<Props>) => view.rerender(<PodcastPlayer {...all} {...more} />) };
}

function theAudio(): HTMLAudioElement {
  const audio = document.querySelector("audio");
  if (audio === null) throw new Error("no <audio> in the player");
  return audio;
}

function knowLength(audio: HTMLAudioElement, seconds: number) {
  Object.defineProperty(audio, "duration", { configurable: true, value: seconds });
  fireEvent(audio, new Event("loadedmetadata"));
}

function playTo(audio: HTMLAudioElement, seconds: number) {
  audio.currentTime = seconds;
  fireEvent(audio, new Event("timeupdate"));
}

/** The app's tray commands, recorded; the tray's menu is heard through mocked events. */
function mockTray(): Call[] {
  const calls: Call[] = [];
  mockIPC(
    (cmd, args) => {
      calls.push({ cmd, args });
      return null;
    },
    { shouldMockEvents: true },
  );
  return calls;
}

beforeEach(() => {
  vi.restoreAllMocks();
  mockConvertFileSrc("windows");
});

describe("PodcastPlayer", () => {
  it("names the podcast, its notebook and length, and keeps the time and the slider with the playback (С5м)", () => {
    stubPlayback();
    renderPlayer();
    const dialog = screen.getByRole("dialog", { name: "Подкаст" });
    expect(within(dialog).getByText(/Подкаст · сегодня 10:00 ·/)).toBeInTheDocument();
    expect(within(dialog).getByText("podcast-2026-12-10-100000.mp3")).toBeInTheDocument();
    expect(within(dialog).getByText("Аудиообзор проекта")).toBeInTheDocument();
    const audio = theAudio();
    expect(audio.getAttribute("src")).toContain("podcast-2026-12-10-100000.mp3");
    expect(audio).not.toHaveAttribute("controls");

    knowLength(audio, EIGHTEEN_42);
    playTo(audio, 42);

    expect(within(dialog).getByText("Блокнот «LivingDocs» · 18:42")).toBeInTheDocument();
    expect(within(dialog).getByText("0:42")).toBeInTheDocument();
    expect(within(dialog).getByText("−18:00")).toBeInTheDocument();
    const slider = within(dialog).getByRole("slider", { name: "Позиция" });
    expect(slider).toHaveValue("42");

    fireEvent.change(slider, { target: { value: "600" } });
    expect(audio.currentTime).toBe(600);
    expect(within(dialog).getByText("10:00")).toBeInTheDocument();
    expect(within(dialog).getByText("−8:42")).toBeInTheDocument();
  });

  it("plays and pauses, jumps 15 s held by the start and the end, and turns the speed round (С5м)", async () => {
    const { play, pause } = stubPlayback();
    const onPlayingChange = vi.fn();
    const user = userEvent.setup();
    renderPlayer({ onPlayingChange });
    const dialog = screen.getByRole("dialog", { name: "Подкаст" });
    const audio = theAudio();
    knowLength(audio, EIGHTEEN_42);

    await user.click(within(dialog).getByRole("button", { name: "Играть" }));
    expect(play).toHaveBeenCalledTimes(1);
    expect(onPlayingChange).toHaveBeenLastCalledWith(true);
    await user.click(within(dialog).getByRole("button", { name: "Пауза" }));
    expect(pause).toHaveBeenCalledTimes(1);
    expect(onPlayingChange).toHaveBeenLastCalledWith(false);

    playTo(audio, 10);
    await user.click(within(dialog).getByRole("button", { name: "Вперёд на 15 секунд" }));
    expect(audio.currentTime).toBe(25);
    await user.click(within(dialog).getByRole("button", { name: "Назад на 15 секунд" }));
    await user.click(within(dialog).getByRole("button", { name: "Назад на 15 секунд" }));
    expect(audio.currentTime).toBe(0);
    playTo(audio, EIGHTEEN_42 - 5);
    await user.click(within(dialog).getByRole("button", { name: "Вперёд на 15 секунд" }));
    expect(audio.currentTime).toBe(EIGHTEEN_42);

    const speed = within(dialog).getByRole("button", { name: "Скорость" });
    const seen: [string, number][] = [[speed.textContent ?? "", audio.playbackRate]];
    for (let turn = 0; turn < 4; turn += 1) {
      await user.click(speed);
      seen.push([speed.textContent ?? "", audio.playbackRate]);
    }
    expect(seen).toEqual([
      ["1×", 1],
      ["1,25×", 1.25],
      ["1,5×", 1.5],
      ["2×", 2],
      ["1×", 1],
    ]);
  });

  it("pauses on Space, steps 5 s on ← →, and collapses — not closes — on Escape and «Свернуть» (С5м)", async () => {
    const { play, pause } = stubPlayback();
    const onCollapse = vi.fn();
    const onClose = vi.fn();
    const user = userEvent.setup();
    renderPlayer({ onCollapse, onClose });
    const dialog = screen.getByRole("dialog", { name: "Подкаст" });
    expect(within(dialog).getByText("Пробел — пауза · ← → — 5 с")).toBeInTheDocument();
    const audio = theAudio();
    knowLength(audio, EIGHTEEN_42);

    await user.keyboard(" ");
    expect(play).toHaveBeenCalledTimes(1);
    await user.keyboard(" ");
    expect(pause).toHaveBeenCalledTimes(1);

    const speed = within(dialog).getByRole("button", { name: "Скорость" });
    speed.focus();
    await user.keyboard(" ");
    expect(speed).toHaveTextContent("1,25×");
    expect(play).toHaveBeenCalledTimes(1);

    playTo(audio, 3);
    await user.keyboard("{ArrowRight}");
    expect(audio.currentTime).toBe(8);
    await user.keyboard("{ArrowLeft}{ArrowLeft}");
    expect(audio.currentTime).toBe(0);

    await user.keyboard("{Escape}");
    expect(onCollapse).toHaveBeenCalledTimes(1);
    await user.click(within(dialog).getByRole("button", { name: "Свернуть" }));
    expect(onCollapse).toHaveBeenCalledTimes(2);
    expect(onClose).not.toHaveBeenCalled();
  });

  it("collapses into the bar over the same playing <audio>, and expands back at the same moment (С5м)", async () => {
    const { pause } = stubPlayback();
    const onExpand = vi.fn();
    const user = userEvent.setup();
    const { rerenderWith } = renderPlayer({ onExpand });
    const audio = theAudio();
    knowLength(audio, EIGHTEEN_42);
    await user.click(screen.getByRole("button", { name: "Играть" }));
    playTo(audio, 192);

    rerenderWith({ expanded: false });

    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    const bar = screen.getByRole("region", { name: "Сейчас играет" });
    expect(theAudio()).toBe(audio);
    expect(pause).not.toHaveBeenCalled();
    expect(within(bar).getByText("Аудиообзор проекта")).toBeInTheDocument();
    expect(within(bar).getByText("Подкаст · сегодня 10:00")).toBeInTheDocument();
    expect(within(bar).getByText("3:12")).toBeInTheDocument();
    expect(within(bar).getByText("18:42")).toBeInTheDocument();
    expect(within(bar).getByRole("slider", { name: "Позиция" })).toHaveValue("192");
    expect(within(bar).getByRole("button", { name: "Пауза" })).toBeInTheDocument();

    await user.click(within(bar).getByRole("button", { name: "Вперёд на 15 секунд" }));
    expect(audio.currentTime).toBe(207);
    await user.click(within(bar).getByRole("button", { name: "Скорость" }));
    expect(audio.playbackRate).toBe(1.25);

    await user.click(within(bar).getByText("Аудиообзор проекта"));
    await user.click(within(bar).getByRole("button", { name: "Развернуть плеер" }));
    expect(onExpand).toHaveBeenCalledTimes(2);

    rerenderWith({ expanded: true });
    expect(theAudio()).toBe(audio);
    expect(within(screen.getByRole("dialog", { name: "Подкаст" })).getByText("3:27")).toBeInTheDocument();
    expect(within(screen.getByRole("dialog", { name: "Подкаст" })).getByRole("button", { name: "Скорость" })).toHaveTextContent("1,25×");
  });

  it("stops the sound on «×» in the bar and on «Закрыть» in the player", async () => {
    const { pause } = stubPlayback();
    const onClose = vi.fn();
    const user = userEvent.setup();
    const { rerenderWith } = renderPlayer({ onClose });
    await user.click(screen.getByRole("button", { name: "Играть" }));

    await user.click(within(screen.getByRole("dialog", { name: "Подкаст" })).getByRole("button", { name: "Закрыть" }));
    expect(pause).toHaveBeenCalledTimes(1);
    expect(onClose).toHaveBeenCalledTimes(1);

    rerenderWith({ expanded: false });
    await user.click(screen.getByRole("button", { name: "Играть" }));
    await user.click(within(screen.getByRole("region", { name: "Сейчас играет" })).getByRole("button", { name: "Закрыть плеер" }));
    expect(pause).toHaveBeenCalledTimes(2);
    expect(onClose).toHaveBeenCalledTimes(2);
  });

  it("keeps the keyboard's place: the bar once collapsed, play once expanded, the opener once closed", async () => {
    stubPlayback();
    const user = userEvent.setup();
    const props: Props = { podcast: PODCAST, expanded: true, onExpand: () => {}, onCollapse: () => {}, onClose: () => {} };
    const { rerender } = render(<button type="button">Карточка</button>);
    screen.getByRole("button", { name: "Карточка" }).focus();
    const view = (player: Partial<Props> | null) => (
      <>
        <button type="button">Карточка</button>
        {player !== null && <PodcastPlayer {...props} {...player} />}
      </>
    );

    rerender(view({}));
    expect(within(screen.getByRole("dialog", { name: "Подкаст" })).getByRole("button", { name: "Играть" })).toHaveFocus();

    rerender(view({ expanded: false }));
    expect(within(screen.getByRole("region", { name: "Сейчас играет" })).getByRole("button", { name: /Аудиообзор проекта/ })).toHaveFocus();

    await user.click(within(screen.getByRole("region", { name: "Сейчас играет" })).getByRole("button", { name: "Развернуть плеер" }));
    rerender(view({ expanded: true }));
    expect(within(screen.getByRole("dialog", { name: "Подкаст" })).getByRole("button", { name: "Играть" })).toHaveFocus();

    rerender(view({ expanded: false }));
    rerender(view(null));
    expect(screen.getByRole("button", { name: "Карточка" })).toHaveFocus();
  });

  it("asks once whether the file is still there when it cannot be read, and tells the verdict it is given (С5и)", () => {
    stubPlayback();
    const onFailed = vi.fn();
    const { rerenderWith } = renderPlayer({ onFailed });
    const dialog = screen.getByRole("dialog", { name: "Подкаст" });

    fireEvent.error(theAudio());
    fireEvent.error(theAudio());

    expect(onFailed).toHaveBeenCalledTimes(1);
    expect(within(dialog).getByText("Проверяю файл…")).toBeInTheDocument();
    expect(within(dialog).queryByRole("slider")).not.toBeInTheDocument();
    expect(within(dialog).queryByRole("button", { name: "Свернуть" })).not.toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: "Закрыть" })).toHaveFocus();

    rerenderWith({ verdict: "missing" });
    expect(within(dialog).getByText("Файл не найден")).toBeInTheDocument();

    rerenderWith({ verdict: "unplayable" });
    expect(within(dialog).getByText("Не удалось воспроизвести подкаст")).toBeInTheDocument();
    expect(within(dialog).queryByText("Файл не найден")).not.toBeInTheDocument();
  });

  describe("the tray (С5н)", () => {
    it("hides the window to the tray from the bar, telling the tray how the podcast stands", async () => {
      stubPlayback();
      const calls = mockTray();
      mockConvertFileSrc("windows");
      const user = userEvent.setup();
      renderPlayer({ expanded: false });
      const bar = screen.getByRole("region", { name: "Сейчас играет" });
      const audio = theAudio();
      knowLength(audio, EIGHTEEN_42);
      playTo(audio, 192);
      await user.click(within(bar).getByRole("button", { name: "Играть" }));

      await user.click(within(bar).getByRole("button", { name: "В трей" }));
      await user.click(within(bar).getByRole("button", { name: "Пауза" }));
      await user.click(within(bar).getByRole("button", { name: "В трей" }));

      expect(callsOf(calls, "hide_to_tray")).toEqual([
        { podcast: { tooltip: "LivingDocs · Подкаст 3:12 / 18:42", paused: false } },
        { podcast: { tooltip: "LivingDocs · Подкаст 3:12 / 18:42 · на паузе", paused: true } },
      ]);
    });

    it("plays, pauses and jumps 15 s as the tray's menu asks", async () => {
      const { play, pause } = stubPlayback();
      mockTray();
      mockConvertFileSrc("windows");
      renderPlayer({ expanded: false });
      const audio = theAudio();
      knowLength(audio, EIGHTEEN_42);
      playTo(audio, 10);
      await act(async () => {});

      await act(() => emit("tray-podcast", "toggle"));
      expect(play).toHaveBeenCalledTimes(1);
      await act(() => emit("tray-podcast", "toggle"));
      expect(pause).toHaveBeenCalledTimes(1);

      await act(() => emit("tray-podcast", "forward"));
      expect(audio.currentTime).toBe(25);
      await act(() => emit("tray-podcast", "back"));
      await act(() => emit("tray-podcast", "back"));
      expect(audio.currentTime).toBe(0);
    });

    it("tells the tray how the podcast stands on each pause change and every 3 s while it plays, not once it ended", () => {
      vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"] });
      try {
        stubPlayback();
        const calls = mockTray();
        mockConvertFileSrc("windows");
        renderPlayer({ expanded: false });
        const bar = screen.getByRole("region", { name: "Сейчас играет" });
        const audio = theAudio();
        const told = () => callsOf(calls, "tray_podcast_state");
        knowLength(audio, EIGHTEEN_42);
        playTo(audio, 192);
        expect(told()).toEqual([]);

        fireEvent.click(within(bar).getByRole("button", { name: "Играть" }));
        playTo(audio, 195);
        act(() => vi.advanceTimersByTime(3000));
        playTo(audio, 198);
        act(() => vi.advanceTimersByTime(3000));
        fireEvent.click(within(bar).getByRole("button", { name: "Пауза" }));
        act(() => vi.advanceTimersByTime(9000));

        expect(told()).toEqual([
          { podcast: { tooltip: "LivingDocs · Подкаст 3:12 / 18:42", paused: false } },
          { podcast: { tooltip: "LivingDocs · Подкаст 3:15 / 18:42", paused: false } },
          { podcast: { tooltip: "LivingDocs · Подкаст 3:18 / 18:42", paused: false } },
          { podcast: { tooltip: "LivingDocs · Подкаст 3:18 / 18:42 · на паузе", paused: true } },
        ]);

        fireEvent.click(within(bar).getByRole("button", { name: "Играть" }));
        playTo(audio, EIGHTEEN_42);
        fireEvent(audio, new Event("pause"));
        fireEvent(audio, new Event("ended"));
        act(() => vi.advanceTimersByTime(9000));

        expect(told().slice(4)).toEqual([
          { podcast: { tooltip: "LivingDocs · Подкаст 3:18 / 18:42", paused: false } },
          { podcast: { tooltip: "LivingDocs · Подкаст 18:42 / 18:42 · на паузе", paused: true } },
        ]);
        expect(within(bar).getByRole("button", { name: "Играть" })).toBeInTheDocument();
      } finally {
        vi.useRealTimers();
      }
    });
  });
});
