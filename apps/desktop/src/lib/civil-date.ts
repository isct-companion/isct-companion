import { intlLocale } from "@app/i18n/locale";
export const JST = "Asia/Tokyo";

/** Parse machine timestamps with an explicit offset, never locale date text. */
export function parseIsoTimestamp(value: unknown): Date | undefined {
  if (
    typeof value !== "string" ||
    !/^\d{4}-\d{2}-\d{2}T(?:[01]\d|2[0-3]):[0-5]\d:[0-5]\d(?:\.\d+)?(?:Z|[+-]\d{2}:\d{2})$/.test(
      value,
    ) ||
    !isCivilDate(value.slice(0, 10))
  )
    return undefined;
  const date = new Date(value);
  return Number.isFinite(date.getTime()) ? date : undefined;
}

/** Date accepts overflow days, so confirm a civil date survives an ISO round trip. */
export function isCivilDate(value: unknown): value is string {
  if (typeof value !== "string" || !/^\d{4}-\d{2}-\d{2}$/.test(value))
    return false;
  const date = new Date(`${value}T00:00:00Z`);
  return (
    Number.isFinite(date.getTime()) && date.toISOString().slice(0, 10) === value
  );
}

/** Shift a validated ISO-shaped civil date without involving the host zone. */
export function addCivilDays(date: string, days: number): string {
  const value = new Date(`${date}T12:00:00Z`);
  value.setUTCDate(value.getUTCDate() + days);
  return value.toISOString().slice(0, 10);
}

/** Monday = 1 … Sunday = 7, for timetable display and navigation. */
export function civilWeekday(date: string): number {
  return new Date(`${date}T12:00:00Z`).getUTCDay() || 7;
}

/** Machine dates must not depend on a locale's display order or separators. */
export function tokyoDate(date: Date): string {
  const parts = new Intl.DateTimeFormat("en-CA", {
    timeZone: JST,
    calendar: "gregory",
    numberingSystem: "latn",
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
  }).formatToParts(date);
  return ["year", "month", "day"]
    .map((type) => parts.find((part) => part.type === type)!.value)
    .join("-");
}

/** `2026/11/29` from a civil date: how a stored date is shown (`formatJst`). */
export function shownDate(civil: string): string {
  return civil.replaceAll("-", "/");
}

/** The short form a date's own place gives the year for: `7/29`. */
export const monthDay = (civil: string) =>
  `${Number(civil.slice(5, 7))}/${Number(civil.slice(8, 10))}`;

/** Minutes since midnight in Japan time. */
export function jstMinutes(date: Date): number {
  const parts = new Intl.DateTimeFormat("en-GB", {
    timeZone: JST,
    numberingSystem: "latn",
    hour: "2-digit",
    minute: "2-digit",
    hourCycle: "h23",
  }).formatToParts(date);
  const hour = Number(parts.find((p) => p.type === "hour")?.value ?? 0);
  const minute = Number(parts.find((p) => p.type === "minute")?.value ?? 0);
  return hour * 60 + minute;
}

/** `HH:MM` in Japan time, as Core writes class start and end times. */
export function jstClock(date: Date): string {
  const minutes = jstMinutes(date);
  return `${String(Math.floor(minutes / 60)).padStart(2, "0")}:${String(minutes % 60).padStart(2, "0")}`;
}

type DateDisplay = {
  date?: boolean;
  weekday?: "short" | "long";
  time?: boolean;
};

/** Display a complete date and time in the academic zone. */
export function formatTimestamp(
  value: unknown,
  locale: string,
): string | undefined {
  const date = value instanceof Date ? value : parseIsoTimestamp(value);
  if (!date) return undefined;
  return formatJst(date, locale, { date: true, time: true }) || undefined;
}

/** Full dates read `2026/11/29` in every language: ISO order with slashes, so
 * a dash only ever joins a range. Only the weekday name follows the UI
 * language. */
export function formatJst(
  value: Date | string,
  locale: string,
  { date: showDate, weekday, time }: DateDisplay,
): string {
  const date =
    value instanceof Date
      ? value
      : isCivilDate(value)
        ? parseIsoTimestamp(`${value}T00:00:00+09:00`)
        : parseIsoTimestamp(value);
  if (!date || !Number.isFinite(date.getTime())) return "";
  const day = showDate ? shownDate(tokyoDate(date)) : undefined;
  const name = weekday
    ? new Intl.DateTimeFormat(intlLocale(locale), {
        weekday,
        timeZone: JST,
        calendar: "gregory",
      }).format(date)
    : undefined;
  const label = day && name ? `${day} (${name})` : (day ?? name);
  return [label, time ? jstClock(date) : undefined].filter(Boolean).join(" ");
}

/** Complete Tokyo date for an ISO timestamp or civil date. */
export function formatDay(
  value: string,
  locale: string,
  options: Omit<DateDisplay, "date"> = {},
): string {
  return formatJst(value, locale, { date: true, ...options });
}
