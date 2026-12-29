import { tokyoDate } from "./civil-date";

export const MINUTE = 60_000;

/** The shell's wall clock, in milliseconds. It runs as far ahead of the
 * system clock as Core's does (only in a demo build, whose bootstrap injects
 * the offset), so the page and Core agree on the moment. */
export function wallNow(): number {
  const offset =
    typeof window === "undefined"
      ? undefined
      : window.__ISCT_COMPANION_CLOCK_OFFSET_MS__;
  return Date.now() + (offset ?? 0);
}

/** The current time floored to the minute. Every Core query that takes `now`
 * uses this one clock, so consumers share request keys within a minute. */
export function minuteNow(at = wallNow()): string {
  return new Date(at - (at % MINUTE)).toISOString();
}

/** The current moment as Core writes instants. */
export const nowIso = () => new Date(wallNow()).toISOString();

/** Today's date in Japan, or the date there at `at`. */
export const tokyoToday = (at: string | number = wallNow()) =>
  tokyoDate(new Date(at));
