import { CalendarCheck } from "lucide-react";
import { blockHalves } from "../../components/timetable/timetable";
import { EmptyState, cx } from "../../components/ui";
import { t } from "../../i18n";
import { formatJst } from "../../lib/civil-date";
import type { TodayAgendaRow } from "../../platform/core-query";
import { DaySlide, ScheduleRead } from "./days";
import {
  SessionButton,
  SessionDetail,
  clockLabel,
  type Sessions,
} from "./sessions";
import { useWeek } from "./use-week";

/** The chosen day's sessions down a line. */
export function DayTimeline({
  today,
  date,
  slide,
  todayRows = [],
  active,
  locale,
  sessions,
}: {
  today: string;
  date: string;
  /** The side the day was stepped from. */
  slide: number;
  /** Core's rows of today, which know what is over, on now and next. */
  todayRows?: readonly TodayAgendaRow[];
  active: boolean;
  locale: string;
  sessions: Sessions;
}) {
  const week = useWeek(date, active);
  const day = week.days?.find((item) => item.date === date);
  const rowOf = new Map(todayRows.map((row) => [row.occurrence.key, row]));
  // The first session the right-click menu works on carries its hint.
  const tipKey = day?.occurrences.find(
    (block) => sessions.actions(block).length > 0,
  )?.key;
  return (
    <section
      className="dayTimeline todaySection"
      aria-label={t("today.timeline")}
    >
      <header>
        <h2>
          {date === today
            ? t("common.today")
            : formatJst(date, locale, { date: true, weekday: "short" })}
        </h2>
        {day?.calendarNotice && <span>{day.calendarNotice}</span>}
      </header>
      <ScheduleRead read={week} rows={3}>
        <DaySlide key={date} slide={slide}>
          {day?.occurrences.length ? (
            day.occurrences.flatMap((occurrence) => {
              const row = rowOf.get(occurrence.key);
              return blockHalves(occurrence).map(({ block }, half) => (
                <SessionButton
                  key={block.key}
                  block={block}
                  sessions={sessions}
                  tip={occurrence.key === tipKey && half === 0}
                  className={cx(
                    "dayAgendaRow",
                    block.kind,
                    row?.highlighted && "focus",
                    row?.status === "earlier" && "earlier",
                  )}
                >
                  <time>
                    {clockLabel(block.startTime)}
                    <small>{clockLabel(block.endTime)}</small>
                  </time>
                  <span className="agendaLine" aria-hidden="true" />
                  <span className="agendaCourse">
                    {row?.highlighted && (
                      <span className="agendaState">
                        {t(row.status === "now" ? "common.now" : "today.next")}
                      </span>
                    )}
                    <b>{block.title}</b>
                    <SessionDetail block={block} />
                  </span>
                </SessionButton>
              ));
            })
          ) : (
            <EmptyState compact icon={CalendarCheck}>
              {t(
                date === today
                  ? "today.nothingScheduledToday"
                  : "today.nothingScheduledThisDay",
              )}
            </EmptyState>
          )}
        </DaySlide>
      </ScheduleRead>
    </section>
  );
}
