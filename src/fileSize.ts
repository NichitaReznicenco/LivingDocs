const STEP = 1024;
const UNITS = ["Б", "КБ", "МБ", "ГБ"];
const ONE_DECIMAL_BELOW = 10;

/**
 * A file's size in binary units with Russian names: under ten of a unit with one decimal after a comma, from ten on
 * whole («1,4 МБ», «26 МБ», «980 КБ»); bytes are always whole. A value that rounds up to a full step moves to the next unit.
 */
export function formatSize(bytes: number): string {
  let unit = 0;
  let value = bytes;
  while (unit < UNITS.length - 1 && Math.round(value) >= STEP) {
    value /= STEP;
    unit += 1;
  }
  if (unit === 0) return `${Math.round(value)} ${UNITS[0]}`;
  const tenth = Math.round(value * 10) / 10;
  const shown = tenth < ONE_DECIMAL_BELOW ? tenth.toFixed(1).replace(".", ",") : String(Math.round(value));
  return `${shown} ${UNITS[unit]}`;
}
