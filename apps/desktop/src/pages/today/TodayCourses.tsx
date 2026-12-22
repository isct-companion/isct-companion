import { CalendarCheck } from "lucide-react";
import { blockHalves } from "../../components/timetable/timetable";
import { EmptyState, cx } from "../../components/ui";
import { t } from "../../i18n";
import { relativeTimeUntil } from "../../i18n/locale";
import { addCivilDays, formatJst } from "../../lib/civil-date";
import type { TodayAgenda } from "../../platform/core-query";
import { FocusCard } from "./FocusCard";
import {
  SessionButton,
  SessionDetail,
  sessionTimes,
  type Sessions,
} from "./sessions";

const instant = (date: string, time: string) => `${date}T${time}:00+09:00`;

/** Today's sessions, opening on the one Core points at, now or next. When
 * today has none left, the next day's class follows them. */
export function TodayCourses({
  agenda,
  now,
  locale,
  sessions,
}: {
  agenda: TodayAgenda;
  now: string;
  locale: string;
  sessions: Sessions;
}) {
  const current = agenda.rows.find((row) => row.highlighted);
  const next = current?.occurrence ?? agenda.nextClass;
  const rows = [
    ...agenda.rows,
    ...(!current && next ? [{ occurrence: next, status: null }] : []),
  ].flatMap(({ occurrence, status }) =>
    blockHalves(occurrence).map(({ block }) => ({ occurrence, block, status })),
  );
  const start = rows.findIndex(({ occurrence }) => occurrence === next);
  const dayOf = (date: string) =>
    date === agenda.today
      ? undefined
      : date === addCivilDays(agenda.today, 1)
        ? t("common.tomorrow")
        : formatJst(date, locale, { date: true, weekday: "short" });
  const countdown = () => {
    // Another day is named in the row itself.
    if (next?.date !== agenda.today) return undefined;
    if (current?.status !== "now")
      return [
        t("today.next"),
        relativeTimeUntil(instant(next.date, next.startTime), now, locale),
      ]
        .filter(Boolean)
        .join(" · ");
    const left =
      Date.parse(instant(next.endDate ?? next.date, next.endTime)) -
      Date.parse(now);
    return [
      t("today.inClass"),
      t("today.countMinLeft", { count: Math.ceil(left / 60_000) }),
    ].join(" · ");
  };
  return (
    <FocusCard
      section="courses"
      title={t("common.courses")}
      aside={<span>{countdown()}</span>}
      tinted
      start={start < 0 ? Math.max(0, rows.length - 1) : start}
      items={rows.map(({ block, status }) => ({
        key: block.key,
        color: block.color,
        row: (
          <SessionButton
            block={block}
            sessions={sessions}
            className={cx("focusRow", status === "earlier" && "earlier")}
          >
            <b>{block.title}</b>
            <span className="focusMeta">
              <time>
                {[dayOf(block.date ?? agenda.today), sessionTimes(block)]
                  .filter(Boolean)
                  .join(" · ")}
              </time>
              <SessionDetail block={block} />
            </span>
          </SessionButton>
        ),
      }))}
    >
      <EmptyState compact icon={CalendarCheck}>
        {t("today.nothingScheduledToday")}
      </EmptyState>
    </FocusCard>
  );
}
