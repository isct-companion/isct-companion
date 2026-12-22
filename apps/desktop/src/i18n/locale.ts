/** UI date formatting; school text has a separate Japanese/English preference. */
export function intlLocale(locale: string) {
  return (
    ({ en: "en-GB", ja: "ja-JP", zh: "zh-CN" } as Record<string, string>)[
      locale
    ] ?? "en-GB"
  );
}

const RELATIVE_UNITS: [Intl.RelativeTimeFormatUnit, number][] = [
  ["day", 86_400_000],
  ["hour", 3_600_000],
  ["minute", 60_000],
];

/** `null` under a minute, so callers can say it in their own words. */
function relativeTime(elapsed: number, locale: string, sign: 1 | -1) {
  if (!Number.isFinite(elapsed) || elapsed < 60_000) return null;
  const [unit, size] =
    RELATIVE_UNITS.find(([, size]) => elapsed >= size) ?? RELATIVE_UNITS[2];
  return new Intl.RelativeTimeFormat(intlLocale(locale), {
    numeric: "auto",
  }).format(sign * Math.floor(elapsed / size), unit);
}

/** "12 minutes ago" in the UI language. */
export const relativeTimeAgo = (at: string, now: string, locale: string) =>
  relativeTime(Date.parse(now) - Date.parse(at), locale, -1);

/** "in 12 minutes" in the UI language. */
export const relativeTimeUntil = (at: string, now: string, locale: string) =>
  relativeTime(Date.parse(at) - Date.parse(now), locale, 1);
