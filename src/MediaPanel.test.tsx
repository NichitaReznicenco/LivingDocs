import { act, fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { mockConvertFileSrc, mockIPC } from "@tauri-apps/api/mocks";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { CommandError, InfographicImage, MediaState, MediaFile } from "./api";
import { MediaPanel } from "./MediaPanel";

type GenerateHandler = () => InfographicImage | Promise<InfographicImage>;
type FileHandler = () => MediaFile | Promise<MediaFile>;
/** A state answer; `podcast` or `video` left out means none is kept. */
type StateAnswer = Omit<MediaState, "podcast" | "video"> & { podcast?: MediaFile | null; video?: MediaFile | null };
type StateHandler = (root: string) => StateAnswer | Promise<StateAnswer>;

const nothingKept: StateAnswer = { infographic: null, generating: null };

const noPodcast: FileHandler = () => Promise.reject(new Error("no podcast scripted"));
const noVideo: FileHandler = () => Promise.reject(new Error("no video scripted"));

function mockMedia(
  onGenerate: GenerateHandler,
  {
    supported = true,
    onState = (() => nothingKept) as StateHandler,
    onPodcast = noPodcast,
    onVideo = noVideo,
  }: { supported?: boolean; onState?: StateHandler; onPodcast?: FileHandler; onVideo?: FileHandler } = {},
) {
  const calls: Array<{ cmd: string; args: unknown }> = [];
  mockIPC((cmd, args) => {
    calls.push({ cmd, args });
    if (cmd === "media_supported") return supported;
    if (cmd === "infographic") return onGenerate();
    if (cmd === "podcast") return onPodcast();
    if (cmd === "video") return onVideo();
    if (cmd === "media_state")
      return Promise.resolve(onState((args as { root: string }).root)).then((state) => ({
        podcast: null,
        video: null,
        ...state,
      }));
    throw new Error(`unexpected command ${cmd}`);
  });
  return calls;
}

const image: InfographicImage = {
  path: "C:\\Users\\me\\AppData\\Roaming\\dev.livingdocs.desktop\\media\\fake\\ab12\\infographic.png",
  data_url: "data:image/png;base64,iVBORw0KGgo=",
  made_at: "2026-11-09T22:41:05.123+03:00",
};

const otherImage: InfographicImage = {
  path: "C:\\Users\\me\\AppData\\Roaming\\dev.livingdocs.desktop\\media\\fake\\cd34\\infographic.png",
  data_url: "data:image/png;base64,iVBORw0KGgoOTHER=",
  made_at: "2026-11-08T09:05:00+03:00",
};

const rateLimited: CommandError = {
  kind: "provider",
  message: "Gemini Notebook исчерпал лимит генерации. Попробуйте снова через несколько часов",
};

const generateButton = () => screen.findByRole("button", { name: "Инфографика" });

function renderPanel(root = "D:\\LivingDocs") {
  return render(<MediaPanel root={root} provider="fake" />);
}

function stateCalls(calls: Array<{ cmd: string; args: unknown }>) {
  return calls.filter((call) => call.cmd === "media_state");
}

afterEach(() => {
  vi.useRealTimers();
});

describe("MediaPanel", () => {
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
    expect(screen.getByText("Сохранено: infographic.png")).toHaveAttribute("title", image.path);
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
      message: "Проект ещё не синхронизирован — дождитесь «Знания актуальны» в шапке чата",
    };
    mockMedia(() => Promise.reject(notSynced));
    const user = userEvent.setup();
    renderPanel();

    await user.click(await generateButton());

    expect(await screen.findByRole("status")).toHaveTextContent("дождитесь «Знания актуальны» в шапке чата");
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("hides the button when the provider cannot generate media", async () => {
    const calls = mockMedia(() => image, { supported: false });
    renderPanel();

    await vi.waitFor(() => expect(calls.some((call) => call.cmd === "media_supported")).toBe(true));
    await act(async () => {});

    expect(screen.queryByRole("button", { name: "Инфографика" })).not.toBeInTheDocument();
  });

  it("shows the image only while its project folder is typed", async () => {
    const kept = new Map<string, InfographicImage>();
    mockMedia(
      () => {
        kept.set("D:\\LivingDocs", image);
        return image;
      },
      { onState: (root) => ({ infographic: kept.get(root) ?? null, generating: null }) },
    );
    const user = userEvent.setup();
    const { rerender } = render(<MediaPanel root={"D:\\LivingDocs"} provider="fake" />);
    await user.click(await generateButton());
    expect(await screen.findByRole("img")).toBeInTheDocument();

    rerender(<MediaPanel root={"D:\\Other"} provider="fake" />);
    expect(screen.queryByRole("img")).not.toBeInTheDocument();
    expect(screen.queryByText(/Сохранено/)).not.toBeInTheDocument();

    rerender(<MediaPanel root={"D:\\LivingDocs"} provider="fake" />);
    expect(await screen.findByRole("img", { name: "Инфографика проекта LivingDocs" })).toBeInTheDocument();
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

  describe("opening the infographic large", () => {
    const keptImage = () => mockMedia(() => image, { onState: () => ({ infographic: image, generating: null }) });
    const openButton = () => screen.findByRole("button", { name: "Открыть инфографику крупно" });

    const largeImage = () => within(screen.getByRole("dialog")).getByRole("img", { name: "Инфографика проекта LivingDocs" });

    it("opens only the image over the window, without any buttons, and Esc closes it", async () => {
      keptImage();
      const user = userEvent.setup();
      renderPanel();

      await user.click(await openButton());

      expect(largeImage()).toHaveAttribute("src", image.data_url);
      expect(within(screen.getByRole("dialog")).queryAllByRole("button")).toHaveLength(0);

      await user.keyboard("{Escape}");

      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
      expect(await openButton()).toHaveFocus();
    });

    it("closes on a click beside the image", async () => {
      keptImage();
      const user = userEvent.setup();
      renderPanel();
      await user.click(await openButton());

      fireEvent.click(screen.getByRole("dialog"));

      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    });

    it("switches between fitting the window and the natural size on a click on the image", async () => {
      keptImage();
      const user = userEvent.setup();
      renderPanel();
      await user.click(await openButton());

      await user.click(largeImage());
      expect(screen.getByRole("dialog")).toHaveClass("image-modal--natural");

      await user.click(largeImage());
      expect(screen.getByRole("dialog")).not.toHaveClass("image-modal--natural");
    });
  });

  describe("after the window opens again", () => {
    it("shows the project's kept infographic and when it was made", async () => {
      const calls = mockMedia(() => image, { onState: () => ({ infographic: image, generating: null }) });
      renderPanel();

      const shown = await screen.findByRole("img", { name: "Инфографика проекта LivingDocs" });

      expect(shown).toHaveAttribute("src", image.data_url);
      expect(screen.getByText("Сохранено: infographic.png")).toHaveAttribute("title", image.path);
      expect(screen.getByText("сделана 09.11.2026 22:41")).toBeInTheDocument();
      expect(stateCalls(calls)).toContainEqual({ cmd: "media_state", args: { root: "D:\\LivingDocs" } });
      expect(calls.some((call) => call.cmd === "infographic")).toBe(false);
      expect(await generateButton()).toBeEnabled();
    });

    it("shows another folder's own infographic, or none, and the first one again on return", async () => {
      const kept: Record<string, InfographicImage> = { "D:\\LivingDocs": image, "D:\\Other": otherImage };
      mockMedia(() => image, { onState: (root) => ({ infographic: kept[root] ?? null, generating: null }) });
      const { rerender } = renderPanel();
      expect(await screen.findByRole("img")).toHaveAttribute("src", image.data_url);

      rerender(<MediaPanel root={"D:\\Other"} provider="fake" />);
      expect(await screen.findByRole("img", { name: "Инфографика проекта Other" })).toHaveAttribute(
        "src",
        otherImage.data_url,
      );

      rerender(<MediaPanel root={"D:\\Empty"} provider="fake" />);
      await vi.waitFor(() => expect(screen.queryByRole("img")).not.toBeInTheDocument());

      rerender(<MediaPanel root={"D:\\LivingDocs"} provider="fake" />);
      expect(await screen.findByRole("img", { name: "Инфографика проекта LivingDocs" })).toHaveAttribute(
        "src",
        image.data_url,
      );
    });

    it("asks again for the kept infographic when the provider changes", async () => {
      let provider: "fake" | "notebooklm" = "fake";
      const calls = mockMedia(() => image, {
        onState: () => ({ infographic: provider === "fake" ? image : null, generating: null }),
      });
      const { rerender } = renderPanel();
      expect(await screen.findByRole("img")).toBeInTheDocument();

      provider = "notebooklm";
      rerender(<MediaPanel root={"D:\\LivingDocs"} provider="notebooklm" />);

      await vi.waitFor(() => expect(screen.queryByRole("img")).not.toBeInTheDocument());
      expect(stateCalls(calls).length).toBeGreaterThanOrEqual(2);
      expect(await generateButton()).toBeEnabled();
    });

    it("shows a generation still running, then its image once it finishes", async () => {
      vi.useFakeTimers();
      let generating = true;
      mockMedia(() => image, {
        onState: () => (generating ? { infographic: null, generating: "infographic" } : { infographic: image, generating: null }),
      });
      renderPanel();
      await act(async () => {});
      await act(async () => {});

      const status = screen.getByRole("status");
      expect(status).toHaveTextContent("Инфографика генерируется…");
      expect(status).not.toHaveTextContent("·");
      expect(screen.getByRole("button", { name: "Инфографика" })).toBeDisabled();

      generating = false;
      await act(async () => {
        vi.advanceTimersByTime(3_000);
      });
      await act(async () => {});

      expect(screen.getByRole("img", { name: "Инфографика проекта LivingDocs" })).toHaveAttribute(
        "src",
        image.data_url,
      );
      expect(screen.queryByRole("status")).not.toBeInTheDocument();
      expect(screen.getByRole("button", { name: "Инфографика" })).toBeEnabled();
    });

    it("drops an image that cannot be shown and keeps the button available", async () => {
      mockMedia(() => image, { onState: () => ({ infographic: image, generating: null }) });
      renderPanel();

      fireEvent.error(await screen.findByRole("img"));

      expect(screen.queryByRole("img")).not.toBeInTheDocument();
      expect(screen.queryByText(/Сохранено/)).not.toBeInTheDocument();
      expect(await generateButton()).toBeEnabled();
    });

    it("stays usable when the kept infographic cannot be looked up", async () => {
      const calls = mockMedia(() => image, { onState: () => Promise.reject(new Error("ipc down")) });
      renderPanel();

      await vi.waitFor(() => expect(stateCalls(calls)).toHaveLength(1));
      await act(async () => {});

      expect(screen.queryByRole("alert")).not.toBeInTheDocument();
      expect(await generateButton()).toBeEnabled();
    });

    it("does not let a run finishing after a folder switch take the new folder's image away", async () => {
      let release: (done: InfographicImage) => void = () => {};
      mockMedia(() => new Promise((resolve) => (release = resolve)), {
        onState: (root) => ({ infographic: root === "D:\\Other" ? otherImage : null, generating: null }),
      });
      const user = userEvent.setup();
      const { rerender } = renderPanel();
      await user.click(await generateButton());

      rerender(<MediaPanel root={"D:\\Other"} provider="fake" />);
      expect(await screen.findByRole("img")).toHaveAttribute("src", otherImage.data_url);
      await act(async () => release(image));

      expect(screen.getByRole("img", { name: "Инфографика проекта Other" })).toHaveAttribute(
        "src",
        otherImage.data_url,
      );
    });

    it("drops the status of a generation still running once the folder is cleared", async () => {
      mockMedia(() => image, { onState: () => ({ infographic: null, generating: "infographic" }) });
      const { rerender } = renderPanel();
      expect(await screen.findByRole("status")).toHaveTextContent("Инфографика генерируется…");

      rerender(<MediaPanel root="" provider="fake" />);

      await vi.waitFor(() => expect(screen.queryByRole("status")).not.toBeInTheDocument());
    });

    it("keeps waiting for a running generation when one lookup fails", async () => {
      vi.useFakeTimers();
      const answers: Array<() => StateAnswer | Promise<StateAnswer>> = [
        () => ({ infographic: null, generating: "infographic" }),
        () => Promise.reject(new Error("ipc hiccup")),
        () => ({ infographic: image, generating: null }),
      ];
      mockMedia(() => image, { onState: () => (answers.shift() ?? (() => ({ infographic: image, generating: null })))() });
      renderPanel();
      await act(async () => {});
      await act(async () => {});
      expect(screen.getByRole("status")).toHaveTextContent("Инфографика генерируется…");

      await act(async () => {
        vi.advanceTimersByTime(3_000);
      });
      await act(async () => {});
      expect(screen.getByRole("status")).toHaveTextContent("Инфографика генерируется…");
      expect(screen.getByRole("button", { name: "Инфографика" })).toBeDisabled();

      await act(async () => {
        vi.advanceTimersByTime(3_000);
      });
      await act(async () => {});
      expect(screen.getByRole("img")).toHaveAttribute("src", image.data_url);
    });

    it("keeps the elapsed counter of the user's own run when coming back to its folder", async () => {
      let generatingFor: string | null = null;
      const calls = mockMedia(
        () => {
          generatingFor = "D:\\LivingDocs";
          return new Promise(() => {});
        },
        { onState: (root) => ({ infographic: null, generating: root === generatingFor ? "infographic" : null }) },
      );
      const user = userEvent.setup();
      const { rerender } = renderPanel();
      await user.click(await generateButton());

      rerender(<MediaPanel root={"D:\\Other"} provider="fake" />);
      rerender(<MediaPanel root={"D:\\LivingDocs"} provider="fake" />);
      await vi.waitFor(() =>
        expect(stateCalls(calls).filter((call) => (call.args as { root: string }).root === "D:\\LivingDocs")).toHaveLength(2),
      );
      await act(async () => {});

      expect(screen.getByRole("status")).toHaveTextContent("обычно 2–3 минуты");
    });

    it("does not let a late answer about the kept infographic undo a run the user started", async () => {
      let answerState: (state: StateAnswer) => void = () => {};
      const calls = mockMedia(() => image, {
        onState: () => new Promise((resolve) => (answerState = resolve)),
      });
      const user = userEvent.setup();
      renderPanel();
      await vi.waitFor(() => expect(stateCalls(calls)).toHaveLength(1));

      await user.click(await generateButton());
      expect(await screen.findByRole("img")).toHaveAttribute("src", image.data_url);

      await act(async () => answerState({ infographic: null, generating: "infographic" }));

      expect(screen.getByRole("img")).toHaveAttribute("src", image.data_url);
      expect(screen.queryByRole("status")).not.toBeInTheDocument();
      expect(await generateButton()).toBeEnabled();
    });
  });

  describe("podcast", () => {
    const podcast: MediaFile = {
      path: "C:\\Users\\me\\AppData\\Roaming\\dev.livingdocs.desktop\\media\\fake\\ab12\\podcast.m4a",
      made_at: "2026-11-10T01:05:00+03:00",
    };
    const podcastButton = () => screen.findByRole("button", { name: "Подкаст" });
    const player = () => screen.findByLabelText("Подкаст проекта LivingDocs");

    beforeEach(() => {
      mockConvertFileSrc("windows");
    });

    it("shows that the podcast takes tens of minutes, then a player for the saved file", async () => {
      let release: (done: MediaFile) => void = () => {};
      const calls = mockMedia(() => image, { onPodcast: () => new Promise((resolve) => (release = resolve)) });
      const user = userEvent.setup();
      renderPanel();

      await user.click(await podcastButton());

      expect(await screen.findByRole("status")).toHaveTextContent("Подкаст генерируется — обычно 10–30 минут · 0:00");
      expect(await podcastButton()).toBeDisabled();
      expect(await generateButton()).toBeDisabled();
      expect(calls).toContainEqual({ cmd: "podcast", args: { root: "D:\\LivingDocs" } });

      release(podcast);

      const audio = await player();
      expect(audio.tagName).toBe("AUDIO");
      expect(audio.getAttribute("src")).toMatch(/^http:\/\/asset\.localhost\/C%3A%5CUsers%5C.*podcast\.m4a\?v=/);
      expect(screen.getByText("Сохранено: podcast.m4a")).toHaveAttribute("title", podcast.path);
      expect(screen.getByText("сделан 10.11.2026 01:05")).toBeInTheDocument();
      expect(await podcastButton()).toBeEnabled();
      expect(await generateButton()).toBeEnabled();
    });

    it("keeps the podcast unavailable while the infographic is generating", async () => {
      mockMedia(() => new Promise(() => {}));
      const user = userEvent.setup();
      renderPanel();

      await user.click(await generateButton());

      expect(await podcastButton()).toBeDisabled();
    });

    it("explains a podcast that was not ready in time and lets the user try again", async () => {
      const timedOut: CommandError = {
        kind: "provider",
        message: "Gemini Notebook не успел сгенерировать подкаст за 45 минут. Попробуйте позже",
      };
      mockMedia(() => image, { onPodcast: () => Promise.reject(timedOut) });
      const user = userEvent.setup();
      renderPanel();

      await user.click(await podcastButton());

      expect(await screen.findByRole("alert")).toHaveTextContent("не успел сгенерировать подкаст за 45 минут");
      expect(await podcastButton()).toBeEnabled();
    });

    it("hides the podcast button when the provider cannot generate media", async () => {
      const calls = mockMedia(() => image, { supported: false });
      renderPanel();

      await vi.waitFor(() => expect(calls.some((call) => call.cmd === "media_supported")).toBe(true));
      await act(async () => {});

      expect(screen.queryByRole("button", { name: "Подкаст" })).not.toBeInTheDocument();
    });

    it("plays the project's kept podcast after the window opens again", async () => {
      mockMedia(() => image, { onState: () => ({ infographic: null, podcast, generating: null }) });
      renderPanel();

      expect(await player()).toBeInTheDocument();
      expect(screen.getByText("сделан 10.11.2026 01:05")).toBeInTheDocument();
    });

    it("shows a podcast still being generated after the window opens, then its player", async () => {
      vi.useFakeTimers();
      let generating = true;
      mockMedia(() => image, {
        onState: () =>
          generating
            ? { infographic: null, podcast: null, generating: "podcast" }
            : { infographic: null, podcast, generating: null },
      });
      renderPanel();
      await act(async () => {});

      expect(screen.getByRole("status")).toHaveTextContent("Подкаст генерируется…");
      expect(screen.getByRole("button", { name: "Подкаст" })).toBeDisabled();
      expect(screen.getByRole("button", { name: "Инфографика" })).toBeDisabled();

      generating = false;
      await act(async () => {
        vi.advanceTimersByTime(3000);
      });

      expect(screen.queryByRole("status")).not.toBeInTheDocument();
      expect(screen.getByLabelText("Подкаст проекта LivingDocs")).toBeInTheDocument();
    });
  });

  describe("video", () => {
    const video: MediaFile = {
      path: "C:\\Users\\me\\AppData\\Roaming\\dev.livingdocs.desktop\\media\\fake\\ab12\\video.mp4",
      made_at: "2026-11-10T09:54:00+02:00",
    };
    const videoButton = () => screen.findByRole("button", { name: "Видео" });
    const player = () => screen.findByLabelText("Видео проекта LivingDocs");

    beforeEach(() => {
      mockConvertFileSrc("windows");
    });

    it("shows that the video takes minutes, then a player for the saved file", async () => {
      let release: (done: MediaFile) => void = () => {};
      const calls = mockMedia(() => image, { onVideo: () => new Promise((resolve) => (release = resolve)) });
      const user = userEvent.setup();
      renderPanel();

      await user.click(await videoButton());

      expect(await screen.findByRole("status")).toHaveTextContent("Видео генерируется — обычно 5–15 минут · 0:00");
      expect(await videoButton()).toBeDisabled();
      expect(screen.getByRole("button", { name: "Подкаст" })).toBeDisabled();
      expect(await generateButton()).toBeDisabled();
      expect(calls).toContainEqual({ cmd: "video", args: { root: "D:\\LivingDocs" } });

      release(video);

      const shown = await player();
      expect(shown.tagName).toBe("VIDEO");
      expect(shown.getAttribute("src")).toMatch(/^http:\/\/asset\.localhost\/C%3A%5CUsers%5C.*video\.mp4\?v=/);
      expect(screen.getByText("Сохранено: video.mp4")).toHaveAttribute("title", video.path);
      expect(screen.getByText("сделано 10.11.2026 09:54")).toBeInTheDocument();
      expect(await videoButton()).toBeEnabled();
    });

    it("keeps the video unavailable while the podcast is generating", async () => {
      mockMedia(() => image, { onPodcast: () => new Promise(() => {}) });
      const user = userEvent.setup();
      renderPanel();

      await user.click(await screen.findByRole("button", { name: "Подкаст" }));

      expect(await videoButton()).toBeDisabled();
    });

    it("explains a video that was not ready in time and lets the user try again", async () => {
      const timedOut: CommandError = {
        kind: "provider",
        message: "Gemini Notebook не успел сгенерировать видео за 30 минут. Попробуйте позже",
      };
      mockMedia(() => image, { onVideo: () => Promise.reject(timedOut) });
      const user = userEvent.setup();
      renderPanel();

      await user.click(await videoButton());

      expect(await screen.findByRole("alert")).toHaveTextContent("не успел сгенерировать видео за 30 минут");
      expect(await videoButton()).toBeEnabled();
    });

    it("plays the project's kept video after the window opens again, after the podcast", async () => {
      const podcast: MediaFile = { ...video, path: video.path.replace("video.mp4", "podcast.m4a") };
      mockMedia(() => image, { onState: () => ({ infographic: null, podcast, video, generating: null }) });
      renderPanel();

      const shown = await player();
      const audio = screen.getByLabelText("Подкаст проекта LivingDocs");
      expect(audio.compareDocumentPosition(shown) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    });

    it("shows a video still being generated after the window opens, then its player", async () => {
      vi.useFakeTimers();
      let generating = true;
      mockMedia(() => image, {
        onState: () =>
          generating
            ? { infographic: null, video: null, generating: "video" }
            : { infographic: null, video, generating: null },
      });
      renderPanel();
      await act(async () => {});

      expect(screen.getByRole("status")).toHaveTextContent("Видео генерируется…");
      expect(screen.getByRole("button", { name: "Видео" })).toBeDisabled();

      generating = false;
      await act(async () => {
        vi.advanceTimersByTime(3000);
      });

      expect(screen.queryByRole("status")).not.toBeInTheDocument();
      expect(screen.getByLabelText("Видео проекта LivingDocs")).toBeInTheDocument();
    });
  });
});
