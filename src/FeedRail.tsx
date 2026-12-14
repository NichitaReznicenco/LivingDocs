import { ActionIcon, ActionKind, actionTitle } from "./ActionTile";
import type { Creating, FeedAction } from "./feedActions";
import { StageRing } from "./StageRing";

const RING_SIZE = 36;

/**
 * The row's actions on the collapsed feed's rail: one icon per kind, named, held and started as the row's tile is.
 * The kinds being created now are told busy, their icons ringed by the arcs of their stage as the feed's card is; the
 * kinds playing now (the podcast in the window's player) carry a dot.
 */
export function FeedRailActions({
  actions,
  creating,
  playing = [],
}: {
  actions: FeedAction[];
  creating: Creating[];
  playing?: ActionKind[];
}) {
  return (
    <>
      {actions.map((action) => {
        const made = creating.find((one) => one.kind === action.kind);
        return (
          <button
            key={action.kind}
            type="button"
            className={`icon-button rail-action rail-action--${action.kind}`}
            aria-label={action.label}
            aria-busy={made !== undefined || undefined}
            title={actionTitle(action.label, action.hints)}
            disabled={action.disabled}
            onClick={action.run}
          >
            {made !== undefined && <StageRing stage={made.stage} size={RING_SIZE} />}
            <ActionIcon kind={action.kind} size={18} />
            {playing.includes(action.kind) && <span aria-hidden="true" className="rail-playing" />}
          </button>
        );
      })}
    </>
  );
}
