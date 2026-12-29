import type {
  CountdownUnit,
  TaskDeadlineView,
} from "@app/generated/persistence";
import { t, type MessageKey } from "@app/i18n";

const UNIT_KEYS: Record<CountdownUnit, MessageKey> = {
  days: "format.durationDays",
  hours: "format.durationHours",
  minutes: "format.countdownMinutes",
  seconds: "format.countdownSeconds",
};

/** `brief` keeps only the days while a day or more is left. */
export function countdownText(
  deadline: TaskDeadlineView,
  locale: string,
  brief = false,
) {
  const number = new Intl.NumberFormat(locale);
  const units =
    brief && deadline.units[0]?.unit === "days"
      ? deadline.units.slice(0, 1)
      : deadline.units;
  const duration = units
    .map(({ unit, count }) =>
      t(UNIT_KEYS[unit], { count: number.format(count) }),
    )
    .join(" ");
  return deadline.state === "overdue"
    ? t("deadlineText.durationAgo", { duration })
    : duration;
}
