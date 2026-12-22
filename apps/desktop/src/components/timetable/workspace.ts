import { dayNames, type Block, type DayColumn } from "./timetable";
import type { PlanningWeek } from "../../platform/core-query";
import { civilWeekday } from "../../lib/civil-date";

/**
 * Adapt Core's recurring planning read model to the timetable display. Pass
 * `today` (a Tokyo civil date) only while the planned quarter is running; its
 * weekday is marked as today.
 */
export function planningColumns(
  view?: Pick<PlanningWeek, "days">,
  today?: string,
): DayColumn[] {
  const weekday = today ? civilWeekday(today) : undefined;
  return (view?.days ?? []).map((day) => ({
    label: dayNames[day.day - 1] ?? "",
    isToday: day.day === weekday,
    blocks: day.blocks as Block[],
  }));
}
