import { ActionIcon, ActionKind, actionTitle } from "./ActionTile";
import type { FeedAction } from "./feedActions";

/**
 * The row's actions on the collapsed feed's rail: one icon per kind, named, held and started as the row's tile is.
 * The kinds being created now are told busy, which rings their icons in their colour; the kinds playing now (the
 * podcast in the window's player) carry a dot.
 */
export function FeedRailActions({
  actions,
  creating,
  playing = [],
}: {
  actions: FeedAction[];
  creating: ActionKind[];
  playing?: ActionKind[];
}) {
  return (
    <>
      {actions.map((action) => (
        <button
          key={action.kind}
          type="button"
          className={`icon-button rail-action rail-action--${action.kind}`}
          aria-label={action.label}
          aria-busy={creating.includes(action.kind) || undefined}
          title={actionTitle(action.label, action.hints)}
          disabled={action.disabled}
          onClick={action.run}
        >
          <ActionIcon kind={action.kind} size={18} />
          {playing.includes(action.kind) && <span aria-hidden="true" className="rail-playing" />}
        </button>
      ))}
    </>
  );
}
