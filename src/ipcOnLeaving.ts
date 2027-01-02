/** The part of the window the guard touches. */
export type Page = Pick<Window, "fetch" | "addEventListener">;

/** Tauri's address of a command: `ipc.localhost` on Windows, the `ipc:` scheme elsewhere. */
const IPC_ADDRESS = /^(ipc:|https?:\/\/ipc\.localhost\/)/;

/**
 * A reload cuts the requests of the page it leaves, and Tauri takes a cut one for a broken protocol and sends its command
 * again: a question went to the notebook twice. From `pagehide` on, such a failure is never told. Not from
 * `beforeunload`: the person may still stay.
 */
export function holdIpcFailuresWhileLeaving(page: Page = window) {
  const real = page.fetch;
  let leaving = false;
  page.addEventListener("pagehide", () => {
    leaving = true;
  });
  page.addEventListener("pageshow", () => {
    leaving = false;
  });
  page.fetch = (input, init) =>
    real.call(page, input, init).catch((failure: unknown) => {
      if (leaving && IPC_ADDRESS.test(String(input))) return new Promise<Response>(() => {});
      throw failure;
    });
}
