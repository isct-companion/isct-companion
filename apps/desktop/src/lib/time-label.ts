import { useEffect, useState } from "react";
import type { LabelTime, TimeForm } from "../generated/persistence";
import { lookup, t } from "../i18n";
import { wallNow } from "../platform/use-clock";
import { formatJst, tokyoDate } from "./civil-date";

/** The text of a Core label `key` that names a moment: Core says how the
 * key takes it (`form`) and from when it reads as relative
 * (`time.relativeFrom`); this only compares that with the display clock
 * and counts down (sign-in-copy-final.md, "Time"). */
export function timedText(
  key: string,
  form: TimeForm,
  time: LabelTime | null | undefined,
  locale: string,
  values: Record<string, unknown> = {},
  now = wallNow(),
): string | undefined {
  if (!time || form === "none") return lookup(key, values);
  const left = Date.parse(time.at) - now;
  if (form === "seconds")
    return lookup(key, {
      ...values,
      seconds: Math.max(0, Math.ceil(left / 1000)),
    });
  if (now >= Date.parse(time.relativeFrom))
    return lookup(`${key}.in`, { ...values, in: relative(left) });
  return lookup(`${key}.at`, { ...values, at: clockAt(time.at, locale, now) });
}

function relative(left: number) {
  return left < 60_000
    ? t("common.time.inSeconds", {
        count: Math.max(0, Math.ceil(left / 1000)),
      })
    : t("common.time.inMinutes", { count: Math.ceil(left / 60_000) });
}

function clockAt(at: string, locale: string, now: number) {
  const clock = formatJst(at, locale, { time: true });
  const day = new Date(at);
  return tokyoDate(day) === tokyoDate(new Date(now))
    ? t("common.time.today", { clock })
    : t("common.time.onDay", {
        day: formatJst(at, locale, { date: true }),
        clock,
      });
}

/** Re-renders as `timedText` of `time` changes: every second under a
 * minute, every minute otherwise, and when it turns relative. */
export function useLabelClock(time: LabelTime | null | undefined) {
  const [now, setNow] = useState(wallNow);
  useEffect(() => {
    if (!time) return;
    const at = Date.parse(time.at);
    const turn = Date.parse(time.relativeFrom) - now;
    const left = at - now;
    if (left <= 0) return;
    const step = left < 60_000 ? 1_000 : 60_000 - (left % 60_000) || 60_000;
    const delay = turn > 0 ? Math.min(turn, step) : step;
    const timer = window.setTimeout(() => setNow(wallNow()), delay);
    return () => window.clearTimeout(timer);
  }, [time, now]);
  return now;
}
