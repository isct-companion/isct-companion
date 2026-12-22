import { addCivilDays, civilWeekday } from "../../lib/civil-date";
import {
  useScheduleQuery,
  type TimetablePage,
} from "../../platform/core-query";

/** The Monday of the week `date` falls in. */
export const mondayOf = (date: string) =>
  addCivilDays(date, 1 - civilWeekday(date));

/** The days Core shows for the week of `date`, canceled classes included.
 * While another week loads, the last one is not passed off as it. */
export function useWeek(date: string, active: boolean) {
  const monday = mondayOf(date);
  const { value, error, pending, retry } = useScheduleQuery<TimetablePage[]>(
    { kind: "timetableWeeks", monday, reach: 0 },
    active,
  );
  const week = value?.[0];
  const days = week?.monday === monday ? week.agendas : undefined;
  return {
    days,
    loading: pending && !days,
    failed: !days && !pending ? error : undefined,
    retry,
  };
}
