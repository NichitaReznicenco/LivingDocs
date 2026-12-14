import { ActionIcon } from "./ActionTile";
import { formatElapsed, useSecondsSince } from "./elapsed";
import { CREATING_NAMES, Creating, STAGE_NAMES, STAGES, USUALLY } from "./feedActions";

/**
 * What is being created now, atop «Сегодня»: the kind's icon in a dashed frame of its colour, «шаг N из 3 · <stage>»,
 * three segments with the current one pulsing, and the time since it began when that is known.
 */
export function CreatingCard({ creating }: { creating: Creating }) {
  const seconds = useSecondsSince(creating.startedAt);
  const current = STAGES.indexOf(creating.stage);
  return (
    <div role="status" className={`feed-creating feed-creating--${creating.kind}`} title={USUALLY[creating.kind]}>
      <span className="feed-creating-icon">
        <ActionIcon kind={creating.kind} />
      </span>
      <span className="feed-creating-text">
        <span className="visually-hidden">{CREATING_NAMES[creating.kind]}: </span>
        <span className="feed-creating-label">{`шаг ${current + 1} из ${STAGES.length} · ${STAGE_NAMES[creating.stage]}`}</span>
        <span className="feed-creating-steps" aria-hidden="true">
          {STAGES.map((stage, index) => (
            <span
              key={stage}
              className={`feed-creating-step${index < current ? " is-done" : index === current ? " is-current" : ""}`}
            />
          ))}
        </span>
      </span>
      {seconds !== null && <span className="feed-creating-time">{formatElapsed(seconds)}</span>}
    </div>
  );
}
