/** Calendar days and months as Japan counts them. */
const DAY_MS = 86_400_000;

export function day(offsetDays = 0, now = Date.now()): string {
  return new Date(now + 9 * 3_600_000 + offsetDays * DAY_MS)
    .toISOString()
    .slice(0, 10);
}

/** The semester a day belongs to: April to September, or October to March. */
export function semester(date = day()): string {
  const year = Number(date.slice(0, 4));
  const number = Number(date.slice(5, 7));
  if (number >= 10) return `${year}-2`;
  return number >= 4 ? `${year}-1` : `${year - 1}-2`;
}
