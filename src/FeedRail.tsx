import { ActionIcon, ActionKind, actionTitle } from "./ActionTile";
import type { FeedAction } from "./feedActions";

/**
 * The row's actions on the collapsed feed's rail: one icon per kind, named, held and started as the row's tile is.
 * The kinds being created now are told busy, which rings their icons in their colour.
 */
export function FeedRailActions({ actions, creating }: { actions: FeedAction[]; creating: ActionKind[] }) {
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
        </button>
      ))}
    </>
  );
}
