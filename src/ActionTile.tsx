/** What the right column can make, as the mockup names the kinds; each has its icon and its colour (`--hue-<kind>`). */
export type ActionKind = "sum" | "report" | "doc" | "info" | "pod" | "vid";

const ACTION_ICONS: Record<ActionKind, string> = {
  sum: "M8 6h13M8 12h13M8 18h13M3 6h.01M3 12h.01M3 18h.01",
  report: "M3 7V5a2 2 0 0 1 2-2h2M17 3h2a2 2 0 0 1 2 2v2M21 17v2a2 2 0 0 1-2 2h-2M7 21H5a2 2 0 0 1-2-2v-2M7 12h10",
  doc: "M14 3H6a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V9zM14 3v6h6M9 13h6M9 17h4",
  info: "M3 5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2zM21 15l-5-5L5 21",
  pod: "M9 5a3 3 0 0 1 6 0v6a3 3 0 0 1-6 0zM5 10a7 7 0 0 0 14 0M12 17v5",
  vid: "M4 6h10a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2zM16 10l6-3v10l-6-3",
};

/** The kind's icon at `size` px, drawn in the current colour. */
export function ActionIcon({ kind, size = 16 }: { kind: ActionKind; size?: number }) {
  return (
    <svg aria-hidden="true" width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round">
      <path d={ACTION_ICONS[kind]} />
    </svg>
  );
}

/** An action's tooltip: its full name, then why it may be held. */
export function actionTitle(label: string, hints: string[]): string {
  return hints.length === 0 ? label : `${label}. ${hints.join(" ")}`;
}

/**
 * One action of the feed's row: a 32px badge in the kind's colour over a short caption. The full name is the button's
 * name (`label`); `hints` say why it may be held and go into its `title`, while the page keeps them as the description.
 */
export function ActionTile({
  kind,
  caption,
  label,
  hints = [],
  describedBy,
  disabled = false,
  onClick,
}: {
  kind: ActionKind;
  caption: string;
  label: string;
  hints?: string[];
  describedBy?: string;
  disabled?: boolean;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      className={`action-tile action-tile--${kind}`}
      aria-label={label}
      title={actionTitle(label, hints)}
      aria-describedby={describedBy}
      disabled={disabled}
      onClick={onClick}
    >
      <span className="action-badge">
        <ActionIcon kind={kind} />
      </span>
      {caption}
    </button>
  );
}
