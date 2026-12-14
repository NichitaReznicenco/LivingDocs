import type { CreationStage } from "./api";
import { STAGE_NAMES, STAGES } from "./feedActions";

const STROKE = 2.5;
const FULL_TURN = 360;
const GAP_DEGREES = 16;

function pointAt(center: number, radius: number, degrees: number): string {
  const radians = ((degrees - FULL_TURN / 4) * Math.PI) / 180;
  return `${(center + radius * Math.cos(radians)).toFixed(2)} ${(center + radius * Math.sin(radians)).toFixed(2)}`;
}

/**
 * A ring of three arcs round a kind's icon, one per stage from the top clockwise: the stages passed in the kind's colour,
 * the current one in it too and pulsing, the ones to come grey. It is the creation's progress bar, the stage its value.
 */
export function StageRing({ stage, size }: { stage: CreationStage; size: number }) {
  const current = STAGES.indexOf(stage);
  const center = size / 2;
  const radius = (size - STROKE) / 2;
  const span = FULL_TURN / STAGES.length;
  return (
    <svg
      role="progressbar"
      aria-label="Этап создания"
      aria-valuemin={1}
      aria-valuemax={STAGES.length}
      aria-valuenow={current + 1}
      aria-valuetext={STAGE_NAMES[stage]}
      className="stage-ring"
      width={size}
      height={size}
      viewBox={`0 0 ${size} ${size}`}
    >
      {STAGES.map((one, index) => {
        const from = pointAt(center, radius, index * span + GAP_DEGREES / 2);
        const to = pointAt(center, radius, (index + 1) * span - GAP_DEGREES / 2);
        const state = index < current ? " is-done" : index === current ? " is-current" : "";
        return <path key={one} className={`stage-arc${state}`} d={`M ${from} A ${radius} ${radius} 0 0 1 ${to}`} />;
      })}
    </svg>
  );
}
