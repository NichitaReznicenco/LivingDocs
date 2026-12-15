import type { CSSProperties } from "react";
import { ActionIcon } from "./ActionTile";
import { formatElapsed, useSecondsSince } from "./elapsed";
import { CREATING_NAMES, Creating, STAGE_NAMES, STAGES, USUALLY } from "./feedActions";
import { StageRing } from "./StageRing";

const RING_SIZE = 40;
const SECONDS_PER_TURN = 60;
const DEGREES_PER_SECOND = 360 / SECONDS_PER_TURN;

/**
 * What is being created now, atop «Сегодня»: the kind's icon ringed by the three arcs of its stages and «шаг N из 3 ·
 * <stage>». At the right, a creation that can be stopped has a stopwatch: its ring fills with the seconds of the minute
 * around the time it runs, and on hover or focus a stop shows inside; a click stops it at once, without asking. One
 * that cannot be stopped shows only the time, when that is known.
 */
export function CreatingCard({ creating }: { creating: Creating }) {
  const seconds = useSecondsSince(creating.startedAt);
  const current = STAGES.indexOf(creating.stage);
  const name = CREATING_NAMES[creating.kind];
  const time = seconds === null ? null : formatElapsed(seconds);
  return (
    <div role="status" className={`feed-creating feed-creating--${creating.kind}`} title={USUALLY[creating.kind]}>
      <span className="feed-creating-badge">
        <StageRing stage={creating.stage} size={RING_SIZE} />
        <span className="feed-creating-icon">
          <ActionIcon kind={creating.kind} />
        </span>
      </span>
      <span className="feed-creating-text">
        <span className="visually-hidden">{name}: </span>
        <span className="feed-creating-label">{`шаг ${current + 1} из ${STAGES.length} · ${STAGE_NAMES[creating.stage]}`}</span>
      </span>
      {creating.stop !== undefined ? (
        <button
          type="button"
          className="feed-creating-dial"
          aria-label={`Остановить создание: ${name}${time === null ? "" : `, идёт ${time}`}`}
          title="Остановить создание"
          style={{ "--sweep": `${seconds === null ? 0 : (seconds % SECONDS_PER_TURN) * DEGREES_PER_SECOND}deg` } as CSSProperties}
          onClick={creating.stop}
        >
          <span aria-hidden="true" className="feed-creating-dial-face">
            {time !== null && <span className="feed-creating-dial-time">{time}</span>}
            <span className="feed-creating-dial-stop" />
          </span>
        </button>
      ) : (
        time !== null && <span className="feed-creating-time">{time}</span>
      )}
    </div>
  );
}
