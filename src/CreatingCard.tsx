import { ActionIcon } from "./ActionTile";
import { formatElapsed, useSecondsSince } from "./elapsed";
import { CREATING_NAMES, Creating, STAGE_NAMES, STAGES, USUALLY } from "./feedActions";
import { StageRing } from "./StageRing";

const RING_SIZE = 40;

/**
 * What is being created now, atop «Сегодня»: the kind's icon ringed by the three arcs of its stages, «шаг N из 3 ·
 * <stage>», and the time since it began when that is known. A stop, shown inside the ring on hover or focus, stops it
 * at once, without asking.
 */
export function CreatingCard({ creating }: { creating: Creating }) {
  const seconds = useSecondsSince(creating.startedAt);
  const current = STAGES.indexOf(creating.stage);
  return (
    <div role="status" className={`feed-creating feed-creating--${creating.kind}`} title={USUALLY[creating.kind]}>
      <span className="feed-creating-badge">
        <StageRing stage={creating.stage} size={RING_SIZE} />
        <span className="feed-creating-icon">
          <ActionIcon kind={creating.kind} />
        </span>
        {creating.stop !== undefined && (
          <button type="button" className="feed-creating-stop" aria-label="Остановить создание" title="Остановить создание" onClick={creating.stop}>
            <span aria-hidden="true" className="feed-creating-stop-square" />
          </button>
        )}
      </span>
      <span className="feed-creating-text">
        <span className="visually-hidden">{CREATING_NAMES[creating.kind]}: </span>
        <span className="feed-creating-label">{`шаг ${current + 1} из ${STAGES.length} · ${STAGE_NAMES[creating.stage]}`}</span>
      </span>
      {seconds !== null && <span className="feed-creating-time">{formatElapsed(seconds)}</span>}
    </div>
  );
}
