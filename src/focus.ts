const FOCUSABLE =
  'button:not(:disabled), input:not(:disabled), select:not(:disabled), textarea:not(:disabled), [href], [tabindex]:not([tabindex="-1"]), [contenteditable="true"]';

/** The controls of `box` in the order Tab goes through them, with those the editor keeps in a root of its own. */
function controlsOf(box: ParentNode): HTMLElement[] {
  return [...box.querySelectorAll<HTMLElement>(`${FOCUSABLE}, .code-editor-host`)]
    .filter((element) => !element.closest("[hidden]"))
    .flatMap((element) => (element.shadowRoot === null ? [element] : controlsOf(element.shadowRoot)));
}

/** What the keyboard is at, inside a shadow root too: the page itself tells only the host of one. */
function activeControl(): Element | null {
  let active = document.activeElement;
  while (active?.shadowRoot?.activeElement) active = active.shadowRoot.activeElement;
  return active;
}

/** Wraps Tab from the last control of `box` to its first and Shift+Tab back, so focus never leaves a modal window. */
export function keepFocusInside(event: KeyboardEvent, box: HTMLElement | null) {
  if (event.key !== "Tab" || event.defaultPrevented || box === null) return;
  const controls = controlsOf(box);
  if (controls.length === 0) return;
  const first = controls[0];
  const last = controls[controls.length - 1];
  const active = activeControl();
  const outside = !box.contains(document.activeElement);
  if (event.shiftKey && (active === first || outside)) {
    event.preventDefault();
    last.focus();
  } else if (!event.shiftKey && (active === last || outside)) {
    event.preventDefault();
    first.focus();
  }
}
