import "@fontsource/ibm-plex-sans/400.css";
import "@fontsource/ibm-plex-sans/500.css";
import "@fontsource/ibm-plex-sans/600.css";
import "@fontsource/jetbrains-mono/400.css";
import "@fontsource/jetbrains-mono/500.css";
import "@fontsource/fraunces/600.css";
import "@fontsource/fraunces/500-italic.css";
import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import { holdIpcFailuresWhileLeaving } from "./ipcOnLeaving";

/* Before the first command of the window. */
holdIpcFailuresWhileLeaving();

/** In `vite dev` outside Tauri the window talks to an in-memory backend, so it can be opened in a browser. */
async function prepareBackend() {
  if (import.meta.env.DEV && !("__TAURI_INTERNALS__" in window)) {
    const { installBrowserBackend } = await import("./dev/browserBackend");
    installBrowserBackend(new URLSearchParams(window.location.search));
  }
}

void prepareBackend().then(() => {
  ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
    <React.StrictMode>
      <App />
    </React.StrictMode>,
  );
});
