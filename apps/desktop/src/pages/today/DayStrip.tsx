import { useVirtualizer } from "@tanstack/react-virtual";
import { useLayoutEffect, useRef, type CSSProperties } from "react";
import { deadlineTone } from "../../components/DueChip";
import { openGroups } from "../../components/assignments/AssignmentGroupList";
import {
  blockHalves,
  dayShort,
  type Block,
} from "../../components/timetable/timetable";
import { ErrorBanner, UiButton, cx } from "../../components/ui";
import { t } from "../../i18n";
import {
  addCivilDays,
  civilWeekday,
  formatJst,
  jstClock,
  tokyoDate,
} from "../../lib/civil-date";
import type { Assignment, Workspace } from "../../lib/model";
import type { TaskView } from "../../platform/core-query";
import {
  SessionButton,
  SessionDetail,
  clockLabel,
  type Sessions,
} from "./sessions";
import { useSidewaysScroll } from "./sideways-scroll";
import { mondayOf, useWeek } from "./use-week";

/** The width of a day (today.css draws it) and of a week, in pixels. */
const DAY = 168;
const WEEK = 7 * DAY;
/** Weeks the strip reaches on either side of this one: a year. */
const REACH = 52;

type Deadline = {
  assignment: Assignment;
  color?: string;
  course?: string;
  time: string;
  tone: string;
};

/** Work still to hand in, by the day it is due. */
function deadlinesByDay(data: Workspace, tasks: TaskView | undefined) {
  const days = new Map<string, Deadline[]>();
  const assignments = new Map(data.assignments.map((item) => [item.id, item]));
  const courses = new Map(data.courses.map((item) => [item.id, item]));
  for (const id of openGroups(tasks?.today).flatMap(({ ids }) => ids)) {
    const assignment = assignments.get(id);
    const deadline = tasks?.deadlines?.[id];
    if (!assignment || !deadline) continue;
    const course = courses.get(assignment.courseId);
    const at = new Date(deadline.at);
    const date = tokyoDate(at);
    const due = {
      assignment,
      color: course?.color,
      course: course?.title,
      time: jstClock(at),
      tone: deadlineTone(deadline),
    };
    days.set(date, [...(days.get(date) ?? []), due]);
  }
  for (const due of days.values())
    due.sort((left, right) => left.time.localeCompare(right.time));
  return days;
}

type Shared = {
  today: string;
  active: boolean;
  locale: string;
  sessions: Sessions;
  deadlines: ReadonlyMap<string, readonly Deadline[]>;
  openTask: (assignmentId: string) => void;
};

/** Every day side by side, scrolled sideways without an end: its sessions,
 * and what is due that day under the course it belongs to. Opens with today
 * in the middle. */
export function DayStrip({
  data,
  tasks,
  ...shared
}: Omit<Shared, "deadlines"> & { data: Workspace; tasks?: TaskView }) {
  const { today } = shared;
  const host = useRef<HTMLDivElement>(null);
  const glideTo = useSidewaysScroll(host);
  const monday = mondayOf(today);
  const weeks = useVirtualizer({
    horizontal: true,
    count: 2 * REACH + 1,
    getScrollElement: () => host.current,
    estimateSize: () => WEEK,
    initialOffset: REACH * WEEK,
    overscan: 1,
    // React Activity may reveal the strip during a lifecycle commit.
    useFlushSync: false,
  });
  const middle = () =>
    REACH * WEEK +
    (civilWeekday(today) - 0.5) * DAY -
    (host.current?.clientWidth ?? 0) / 2;
  // Also runs when the kept page is shown again.
  useLayoutEffect(() => {
    if (host.current) host.current.scrollLeft = middle();
  }, [today]); // eslint-disable-line react-hooks/exhaustive-deps
  const deadlines = deadlinesByDay(data, tasks);
  const drawn = weeks.getVirtualItems();
  return (
    <section className="todaySection" data-today-section="days">
      <header>
        <h2>{t("today.dayByDay")}</h2>
        <UiButton className="textButton" onClick={() => glideTo(middle())}>
          {t("timetable.backToToday")}
        </UiButton>
      </header>
      <div
        ref={host}
        className="dayStrip"
        role="group"
        aria-label={t("today.dayByDay")}
        style={{ "--day-width": `${DAY}px` } as CSSProperties}
      >
        <div
          className="dayStripWeeks"
          style={{
            width: weeks.getTotalSize(),
            paddingLeft: drawn[0]?.start,
          }}
        >
          {drawn.map(({ index }) => (
            <StripWeek
              key={index}
              monday={addCivilDays(monday, 7 * (index - REACH))}
              deadlines={deadlines}
              {...shared}
            />
          ))}
        </div>
      </div>
    </section>
  );
}

function StripWeek({
  monday,
  deadlines,
  ...shared
}: Shared & { monday: string }) {
  const { today, locale } = shared;
  const week = useWeek(monday, shared.active);
  return (
    <div className="stripWeek">
      {dayShort.map((label, offset) => {
        const date = addCivilDays(monday, offset);
        // Core leaves out a weekend with nothing on it; the strip has no gaps.
        const day = week.days?.find((item) => item.date === date);
        return (
          <section
            key={date}
            className={cx(
              "stripDay",
              date === today && "today",
              date < today && "past",
            )}
            aria-label={formatJst(date, locale, {
              date: true,
              weekday: "long",
            })}
          >
            <h3>
              {t(date === today ? "common.today" : label)}{" "}
              <span>
                {Number(date.slice(5, 7))}/{Number(date.slice(8))}
              </span>
            </h3>
            {day?.calendarNotice && (
              <p className="dayNotice">{day.calendarNotice}</p>
            )}
            {offset === 0 && week.failed && (
              <ErrorBanner onRetry={week.retry} title={week.failed}>
                {t("today.scheduleLoadFailed")}
              </ErrorBanner>
            )}
            <StripDay
              blocks={(day?.occurrences ?? [])
                .flatMap(blockHalves)
                .map(({ block }) => block)}
              due={deadlines.get(date) ?? []}
              {...shared}
            />
          </section>
        );
      })}
    </div>
  );
}

function StripDay({
  blocks,
  due,
  sessions,
  openTask,
}: Pick<Shared, "sessions" | "openTask"> & {
  blocks: readonly Block[];
  due: readonly Deadline[];
}) {
  // A course that meets twice in a day has its deadlines after the last class.
  const lastOf = new Map(
    blocks
      .filter((block) => block.kind === "course")
      .map((block) => [block.id, block.key]),
  );
  const deadline = (item: Deadline, own: boolean) => (
    <UiButton
      key={item.assignment.id}
      className={cx("stripDue", item.tone, own && "own")}
      style={{ "--course": item.color } as CSSProperties}
      title={[item.assignment.title, item.course].filter(Boolean).join(" · ")}
      onClick={() => openTask(item.assignment.id)}
    >
      <b>{item.assignment.title}</b>
      <small>{t("today.dueAt", { time: clockLabel(item.time) })}</small>
    </UiButton>
  );
  return (
    <>
      {blocks.map((block) => (
        <div key={block.key}>
          <SessionButton
            block={block}
            sessions={sessions}
            className={cx("stripSession", block.kind)}
          >
            <b>{block.title}</b>
            <span className="stripMeta">
              <time>{clockLabel(block.startTime)}</time>
              <SessionDetail block={block} />
            </span>
          </SessionButton>
          {due
            .filter(
              (item) => lastOf.get(item.assignment.courseId) === block.key,
            )
            .map((item) => deadline(item, false))}
        </div>
      ))}
      {due
        .filter((item) => !lastOf.has(item.assignment.courseId))
        .map((item) => deadline(item, true))}
    </>
  );
}
