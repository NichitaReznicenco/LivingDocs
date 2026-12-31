import "@testing-library/jest-dom/vitest";
import { cleanup } from "@testing-library/react";
import { clearMocks } from "@tauri-apps/api/mocks";
import { afterEach } from "vitest";

/* The editor measures its text and, as jsdom calls itself Safari, asks for the selection in Safari's own way; jsdom has neither. */
document.execCommand ??= () => false;
Range.prototype.getClientRects ??= () => [] as unknown as DOMRectList;

afterEach(() => {
  cleanup();
  clearMocks();
  sessionStorage.clear();
});
