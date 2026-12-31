import { describe, expect, it } from "vitest";

import { holdIpcFailuresWhileLeaving, Page } from "./ipcOnLeaving";

/** A page whose requests all end as the test says. */
function pageWith(ending: () => Promise<Response>) {
  const events = new EventTarget();
  const page: Page = { fetch: ending, addEventListener: events.addEventListener.bind(events) };
  holdIpcFailuresWhileLeaving(page);
  return { page, happens: (name: string) => events.dispatchEvent(new Event(name)) };
}

const cut = () => Promise.reject(new TypeError("Failed to fetch"));

/** How the request stands once everything already due has run. */
function stateOf(request: Promise<Response>) {
  return Promise.race([
    request.then(
      () => "answered",
      () => "failed",
    ),
    new Promise<string>((done) => setTimeout(() => done("waiting"), 0)),
  ]);
}

/** Tauri's address of a command on Windows, and elsewhere. */
const IPC = ["http://ipc.localhost/ask_in_discussion", "https://ipc.localhost/ask_in_discussion", "ipc://localhost/ask_in_discussion"];

describe("IPC requests of a page being left", () => {
  it.each(IPC)("never tells Tauri of the failure of %s, so the command is not sent again", async (address) => {
    const { page, happens } = pageWith(cut);

    happens("pagehide");

    expect(await stateOf(page.fetch(address))).toBe("waiting");
  });

  it("holds a request already under way when the page starts to leave", async () => {
    let fail = () => {};
    const { page, happens } = pageWith(() => new Promise((_, reject) => (fail = () => reject(new TypeError("Failed to fetch")))));
    const request = page.fetch(IPC[0]);

    happens("pagehide");
    fail();

    expect(await stateOf(request)).toBe("waiting");
  });

  it("lets a failure through while the page stays, though it asked before leaving", async () => {
    const { page, happens } = pageWith(cut);

    happens("beforeunload");

    expect(await stateOf(page.fetch(IPC[0]))).toBe("failed");
  });

  it("lets through the failure of a request that is not of IPC", async () => {
    const { page, happens } = pageWith(cut);

    happens("pagehide");

    expect(await stateOf(page.fetch("http://asset.localhost/podcast.mp3"))).toBe("failed");
  });

  it("lets an answer through", async () => {
    const { page, happens } = pageWith(() => Promise.resolve(new Response("{}")));

    happens("pagehide");

    expect(await stateOf(page.fetch(IPC[0]))).toBe("answered");
  });

  it("lets failures through again once the page is shown again", async () => {
    const { page, happens } = pageWith(cut);

    happens("pagehide");
    happens("pageshow");

    expect(await stateOf(page.fetch(IPC[0]))).toBe("failed");
  });
});
