/** Calendar days and months as Japan counts them. */
const DAY_MS = 86_400_000;

export function day(offsetDays = 0, now = Date.now()): string {
  return new Date(now + 9 * 3_600_000 + offsetDays * DAY_MS)
    .toISOString()
    .slice(0, 10);
}

export const month = (now = Date.now()): string => day(0, now).slice(0, 7);

export function monthsBetween(from: string, to: string): number {
  const count = (value: string) =>
    Number(value.slice(0, 4)) * 12 + Number(value.slice(5, 7));
  return count(to) - count(from);
}

/** The semester a day belongs to: April to September, or October to March. */
export function semester(date = day()): string {
  const year = Number(date.slice(0, 4));
  const number = Number(date.slice(5, 7));
  if (number >= 10) return `${year}-2`;
  return number >= 4 ? `${year}-1` : `${year - 1}-2`;
}
