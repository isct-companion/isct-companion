import { CalendarCheck } from "lucide-react";
import { blockHalves } from "../../components/timetable/timetable";
import { EmptyState } from "../../components/ui";
import { t } from "../../i18n";
import { relativeTimeUntil } from "../../i18n/locale";
import { addCivilDays, formatJst } from "../../lib/civil-date";
import type { TodayAgenda } from "../../platform/core-query";
import {
  SessionButton,
  SessionDetail,
  sessionTimes,
  type Sessions,
} from "./sessions";

const instant = (date: string, time: string) =>
  Date.parse(`${date}T${time}:00+09:00`);

/** The class Core points at, now or next: today's, else the next day's. */
export function NextClass({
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
  if (!next)
    return (
      <div className="leadCard" data-today-section="next">
        <EmptyState compact icon={CalendarCheck}>
          {t("widget.noClasses")}
        </EmptyState>
      </div>
    );
  const inClass = current?.status === "now";
  const day =
    next.date === agenda.today
      ? undefined
      : next.date === addCivilDays(agenda.today, 1)
        ? t("common.tomorrow")
        : formatJst(next.date, locale, { date: true, weekday: "short" });
  const minutesLeft = Math.ceil(
    (instant(next.endDate ?? next.date, next.endTime) - Date.parse(now)) /
      60_000,
  );
  const countdown = inClass
    ? t("today.countMinLeft", { count: minutesLeft })
    : relativeTimeUntil(
        new Date(instant(next.date, next.startTime)).toISOString(),
        now,
        locale,
      );
  return (
    <div className="nextClass" data-today-section="next">
      {blockHalves(next).map(({ block }) => (
        <SessionButton
          key={block.key}
          block={block}
          sessions={sessions}
          className="leadCard tinted"
        >
          <span className="leadState">
            <span>{t(inClass ? "today.inClass" : "today.next")}</span>
            <span>{countdown}</span>
          </span>
          <b>{block.title}</b>
          <span className="leadMeta">
            <time>
              {[day, sessionTimes(block)].filter(Boolean).join(" · ")}
            </time>
            <SessionDetail block={block} />
          </span>
        </SessionButton>
      ))}
    </div>
  );
}
