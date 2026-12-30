/** RFC 3339, or the same with a space for the "T", as packages are signed. */
const MOMENT = /^(\d{4})-(\d{2})-(\d{2})[T ](\d{2}):(\d{2})/;

/** A moment read off the app's local time as written: whether it is today, and how a card shows it. */
export function momentOf(at: string, now: Date): { today: boolean; label: string } {
  const parts = MOMENT.exec(at);
  if (parts === null) return { today: false, label: at };
  const [, year, month, day, hour, minute] = parts;
  const today = Number(year) === now.getFullYear() && Number(month) === now.getMonth() + 1 && Number(day) === now.getDate();
  return { today, label: today ? `${hour}:${minute}` : `${day}.${month} ${hour}:${minute}` };
}

/** «сегодня 10:41» or «08.12 10:41»: the moment a viewer names in its title. */
export function whenOf(at: string, now: Date): string {
  const moment = momentOf(at, now);
  return moment.today ? `сегодня ${moment.label}` : moment.label;
}

/** «22.12, 17:13», whatever today is: the moment of something kept in a chat. */
export function dayAndTime(at: string): string {
  const parts = MOMENT.exec(at);
  if (parts === null) return at;
  const [, , month, day, hour, minute] = parts;
  return `${day}.${month}, ${hour}:${minute}`;
}

/** «09.11.2026, 10:00»: a moment that may be of another year. */
export function dateAndTime(at: string): string {
  const parts = MOMENT.exec(at);
  if (parts === null) return at;
  const [, year, month, day, hour, minute] = parts;
  return `${day}.${month}.${year}, ${hour}:${minute}`;
}
