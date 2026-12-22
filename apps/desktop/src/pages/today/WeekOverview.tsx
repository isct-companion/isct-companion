import { CalendarCheck } from "lucide-react";
import {
  blockHalves,
  dayNames,
  dayShort,
} from "../../components/timetable/timetable";
import { EmptyState, SegmentedControl } from "../../components/ui";
import { t } from "../../i18n";
import { civilWeekday } from "../../lib/civil-date";
import { DaySlide, ScheduleRead, useDayChoice } from "./days";
import {
  SessionButton,
  SessionDetail,
  sessionTimes,
  type Sessions,
} from "./sessions";
import { useWeek } from "./use-week";

/** This week by day: a tab per day Core shows, that day's sessions as cards
 * side by side. Its day is its own, apart from the timeline's. */
export function WeekOverview({
  today,
  active,
  sessions,
}: {
  today: string;
  active: boolean;
  sessions: Sessions;
}) {
  const week = useWeek(today, active);
  const { date, slide, choose } = useDayChoice(today);
  // Core leaves out an empty weekend, and a new week drops the old choice.
  const day =
    week.days?.find((item) => item.date === date) ??
    week.days?.find((item) => item.date === today) ??
    week.days?.at(-1);
  return (
    <section className="todaySection" data-today-section="week">
      <header>
        <h2>{t("today.weekOverview")}</h2>
        {day && (
          <SegmentedControl
            size="xs"
            aria-label={t("today.weekOverview")}
            value={day.date}
            onChange={choose}
            data={(week.days ?? []).map((item) => ({
              value: item.date,
              label: `${t(dayShort[civilWeekday(item.date) - 1])} ${Number(item.date.slice(-2))}`,
            }))}
          />
        )}
      </header>
      <ScheduleRead read={week} rows={2}>
        {day && (
          <DaySlide key={day.date} slide={slide}>
            {day.calendarNotice && (
              <p className="dayNotice">{day.calendarNotice}</p>
            )}
            {day.occurrences.length ? (
              <div
                className="sessionCards"
                role="group"
                aria-label={t(dayNames[civilWeekday(day.date) - 1])}
              >
                {day.occurrences.flatMap(blockHalves).map(({ block }) => (
                  <SessionButton
                    key={block.key}
                    block={block}
                    sessions={sessions}
                    className={`sessionCard ${block.kind}`}
                  >
                    <time>{sessionTimes(block)}</time>
                    <b>{block.title}</b>
                    <SessionDetail block={block} />
                  </SessionButton>
                ))}
              </div>
            ) : (
              <EmptyState compact icon={CalendarCheck}>
                {t("today.nothingScheduledThisDay")}
              </EmptyState>
            )}
          </DaySlide>
        )}
      </ScheduleRead>
    </section>
  );
}
