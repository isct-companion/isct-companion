import type { CSSProperties } from "react";
import { EmptyState, UiButton, cx } from "../../components/ui";
import { t } from "../../i18n";
import {
  addCivilDays,
  civilWeekday,
  formatJst,
  jstClock,
  tokyoDate,
} from "../../lib/civil-date";
import type { Workspace } from "../../lib/model";
import type { TaskView } from "../../platform/core-query";
import { openWork } from "./open-work";
import { clockLabel } from "./sessions";

/** Days the chart draws one by one, today first. */
const DAYS = 14;

type Due = {
  id: string;
  title: string;
  /** `9:00`, Tokyo time. */
  time: string;
  course?: string;
  color?: string;
};
type Column = { items: Due[]; title: string };

/** What is still to hand in, by the day it is due: one bar a day for two
 * weeks, a square per assignment in its course's colour, so the days where
 * work gathers stand out. What is overdue stands before the days and what is
 * due later after them. A day's bar picks that day for the rest of Today. */
export function DeadlineCard({
  data,
  tasks,
  today,
  date: chosen,
  choose,
  openAssignments,
}: {
  data: Workspace;
  tasks: TaskView;
  today: string;
  /** The day the rest of Today shows. */
  date: string;
  choose: (date: string) => void;
  /** Lectures' full assignment list. */
  openAssignments: () => void;
}) {
  const { locale } = data.settings;
  const work = openWork(data, tasks);
  const days = Array.from({ length: DAYS }, (_, index) =>
    addCivilDays(today, index),
  );
  const last = days[DAYS - 1];
  const byDay = new Map<string, Due[]>();
  const overdue: Due[] = [];
  const later: Due[] = [];
  for (const { assignment, course, deadline } of work) {
    if (!deadline) continue;
    const due = {
      id: assignment.id,
      title: assignment.title,
      time: clockLabel(jstClock(new Date(deadline.at))),
      course: course?.title,
      color: course?.color,
    };
    const day = tokyoDate(new Date(deadline.at));
    if (deadline.state === "overdue") overdue.push(due);
    else if (day > last) later.push(due);
    else byDay.set(day, [...(byDay.get(day) ?? []), due]);
  }
  const dayName = (date: string) =>
    formatJst(date, locale, { date: true, weekday: "short" });
  const busiest = days.reduce<string | undefined>(
    (best, day) =>
      (byDay.get(day)?.length ?? 0) > (best ? byDay.get(best)!.length : 0)
        ? day
        : best,
    undefined,
  );
  const busiestCount = busiest ? byDay.get(busiest)!.length : 0;
  const column = (items: Due[], title: string): Column => ({
    items,
    title: [
      title,
      ...items.map((item) =>
        [`${item.time} ${item.title}`, item.course].filter(Boolean).join(" · "),
      ),
    ].join("\n"),
  });
  return (
    <section
      className="leadCard deadlineCard"
      aria-label={t("today.deadlines")}
      data-today-section="assignments"
    >
      <header className="leadState">
        <h2>{t("today.deadlines")}</h2>
        <UiButton className="textButton" onClick={openAssignments}>
          {t("common.allAssignments")} ›
        </UiButton>
      </header>
      {work.length === 0 ? (
        <EmptyState compact>{t("widget.noAssignments")}</EmptyState>
      ) : (
        <>
          <div className="deadlineChart">
            {overdue.length > 0 && (
              <Bar
                className="overdue"
                label={t("common.overdue")}
                {...column(overdue, t("common.overdue"))}
              />
            )}
            {days.map((day) => (
              <Bar
                key={day}
                className={cx(
                  civilWeekday(day) > 5 && "weekend",
                  day === today && "today",
                  day === chosen && "chosen",
                )}
                label={
                  day.endsWith("-01")
                    ? `${Number(day.slice(5, 7))}/1`
                    : String(Number(day.slice(8)))
                }
                pick={() => choose(day)}
                pressed={day === chosen}
                {...column(byDay.get(day) ?? [], dayName(day))}
              />
            ))}
            {later.length > 0 && (
              <Bar
                className="later"
                label={t("common.later")}
                {...column(later, t("common.later"))}
              />
            )}
          </div>
          <p className="deadlineSummary">
            {busiestCount > 1
              ? t("today.busiestDay", {
                  date: dayName(busiest!),
                  count: busiestCount,
                })
              : busiest &&
                t("today.nextDeadline", {
                  date: dayName(busiest),
                  time: byDay.get(busiest)![0].time,
                })}
          </p>
        </>
      )}
    </section>
  );
}

/** One column: its squares over its label. A day picks itself; the overdue
 * and later columns only say what they hold. */
function Bar({
  items,
  title,
  label,
  className,
  pick,
  pressed,
}: Column & {
  label: string;
  className?: string;
  pick?: () => void;
  pressed?: boolean;
}) {
  const content = (
    <>
      <span className="deadlineStack" aria-hidden="true">
        {items.map((item) => (
          <i
            key={item.id}
            style={{ "--course": item.color } as CSSProperties}
          />
        ))}
      </span>
      <small aria-hidden="true">{label}</small>
    </>
  );
  return pick ? (
    <UiButton
      className={cx("deadlineBar", className)}
      title={title}
      aria-label={title.replaceAll("\n", ", ")}
      aria-pressed={pressed}
      onClick={pick}
    >
      {content}
    </UiButton>
  ) : (
    <span
      className={cx("deadlineBar", className)}
      title={title}
      role="img"
      aria-label={title.replaceAll("\n", ", ")}
    >
      {content}
    </span>
  );
}
