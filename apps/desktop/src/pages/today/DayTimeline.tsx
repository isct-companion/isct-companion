import type { ReactNode } from "react";
import { CalendarCheck, ChevronLeft, ChevronRight } from "lucide-react";
import { TitleRow } from "../../components/TitleRow";
import { blockHalves } from "../../components/timetable/timetable";
import { EmptyState, Input, UiButton, cx } from "../../components/ui";
import { t } from "../../i18n";
import { addCivilDays, formatJst } from "../../lib/civil-date";
import type { TodayAgendaRow } from "../../platform/core-query";
import { DaySlide, ScheduleRead, useDayChoice } from "./days";
import {
  SessionButton,
  SessionDetail,
  clockLabel,
  type Sessions,
} from "./sessions";
import { useWeek } from "./use-week";

/** One day's sessions down a line, stepped day by day. Nothing else on the
 * page follows its date. */
export function DayTimeline({
  today,
  todayRows = [],
  active,
  locale,
  sessions,
  children,
}: {
  today: string;
  /** Core's rows of today, which know what is over, on now and next. */
  todayRows?: readonly TodayAgendaRow[];
  active: boolean;
  locale: string;
  sessions: Sessions;
  /** What follows the day in the same scroll. */
  children?: ReactNode;
}) {
  const { date, slide, choose } = useDayChoice(today);
  const week = useWeek(date, active);
  const day = week.days?.find((item) => item.date === date);
  const rowOf = new Map(todayRows.map((row) => [row.occurrence.key, row]));
  // The first session the right-click menu works on carries its hint.
  const tipKey = day?.occurrences.find(
    (block) => sessions.actions(block).length > 0,
  )?.key;
  return (
    <section className="dayTimeline" aria-label={t("today.timeline")}>
      <TitleRow>
        <h1>{t("today.timeline")}</h1>
      </TitleRow>
      <div className="paneToolbar">
        <div className="toolPill">
          <UiButton
            aria-label={t("today.previousDay")}
            onClick={() => choose(addCivilDays(date, -1))}
          >
            <ChevronLeft size={14} strokeWidth={1.75} aria-hidden />
          </UiButton>
          <Input
            type="date"
            aria-label={t("common.date")}
            value={date}
            onChange={(event) =>
              event.target.value && choose(event.target.value)
            }
          />
          <UiButton
            aria-label={t("today.nextDay")}
            onClick={() => choose(addCivilDays(date, 1))}
          >
            <ChevronRight size={14} strokeWidth={1.75} aria-hidden />
          </UiButton>
        </div>
        <UiButton
          className="toolPill toolPillButton"
          onClick={() => choose(today)}
        >
          {t("common.today")}
        </UiButton>
      </div>
      <div className="dayTimelineBody">
        <div className="dayTimelineDay">
          <ScheduleRead read={week} rows={3}>
            <DaySlide key={date} slide={slide}>
              <p className="dayNotice">
                {[
                  formatJst(date, locale, { weekday: "long" }),
                  day?.calendarNotice,
                ]
                  .filter(Boolean)
                  .join(" · ")}
              </p>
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
                            {t(
                              row.status === "now"
                                ? "common.now"
                                : "today.next",
                            )}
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
        </div>
        {children}
      </div>
    </section>
  );
}
