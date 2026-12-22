import { CalendarCheck, ChevronRight } from "lucide-react";
import { blockHalves } from "../../components/timetable/timetable";
import { EmptyState } from "../../components/ui";
import { t } from "../../i18n";
import { addCivilDays, formatJst } from "../../lib/civil-date";
import type { TodayAgenda } from "../../platform/core-query";
import {
  SessionButton,
  SessionDetail,
  sessionTimes,
  type Sessions,
} from "./sessions";

/** The class Core points at, now or next: today's, else the next day's. */
export function NextUp({
  agenda,
  locale,
  sessions,
}: {
  agenda: TodayAgenda;
  locale: string;
  sessions: Sessions;
}) {
  const current = agenda.rows.find((row) => row.highlighted);
  const next = current?.occurrence ?? agenda.nextClass;
  if (!next)
    return agenda.rows.length ? null : (
      <EmptyState compact icon={CalendarCheck}>
        {t("today.nothingScheduledToday")}
      </EmptyState>
    );
  const day =
    next.date === agenda.today
      ? undefined
      : next.date === addCivilDays(agenda.today, 1)
        ? t("common.tomorrow")
        : formatJst(next.date, locale, { date: true, weekday: "short" });
  return (
    <section className="nextUps" data-today-section="next">
      {blockHalves(next).map(({ block }) => (
        <SessionButton
          key={block.key}
          block={block}
          sessions={sessions}
          className="nextUp"
        >
          <span className="nextUpState">
            {[t(current?.status === "now" ? "common.now" : "today.next"), day]
              .filter(Boolean)
              .join(" · ")}
          </span>
          <b>{block.title}</b>
          <time>{sessionTimes(block)}</time>
          <SessionDetail block={block} />
          {sessions.open(block) && (
            <span className="nextUpOpen">
              {t("common.viewDetails")}
              <ChevronRight size={14} strokeWidth={1.75} aria-hidden />
            </span>
          )}
        </SessionButton>
      ))}
    </section>
  );
}
