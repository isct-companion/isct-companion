import { useVirtualizer } from "@tanstack/react-virtual";
import { ChevronLeft, ChevronRight } from "lucide-react";
import { useEffect, useLayoutEffect, useRef, type CSSProperties } from "react";
import { deadlineTone } from "../../components/DueChip";
import {
  blockHalves,
  dayShort,
  type Block,
} from "../../components/timetable/timetable";
import {
  ContextMenu,
  ErrorBanner,
  Input,
  UiButton,
  cx,
} from "../../components/ui";
import { t } from "../../i18n";
import {
  addCivilDays,
  formatJst,
  jstClock,
  tokyoDate,
} from "../../lib/civil-date";
import type { Assignment, Workspace } from "../../lib/model";
import type { TaskView } from "../../platform/core-query";
import { openWork, workActions, type HideAssignment } from "./open-work";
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
  for (const { assignment, course, deadline } of openWork(data, tasks)) {
    if (!deadline) continue;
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
  /** The day the page shows beside the strip. */
  date: string;
  choose: (date: string) => void;
  active: boolean;
  locale: string;
  sessions: Sessions;
  deadlines: ReadonlyMap<string, readonly Deadline[]>;
  openTask: (assignmentId: string) => void;
  hideAssignment: HideAssignment;
};

/** Every day side by side, scrolled sideways without an end: its sessions,
 * and what is due that day under the course it belongs to. Opens with today
 * in the middle. */
export function DayStrip({
  data,
  tasks,
  ...shared
}: Omit<Shared, "deadlines"> & { data: Workspace; tasks?: TaskView }) {
  const { today, date, choose } = shared;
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
  const middleOf = (day: string) =>
    REACH * WEEK +
    ((Date.parse(day) - Date.parse(monday)) / 86_400_000 + 0.5) * DAY -
    (host.current?.clientWidth ?? 0) / 2;
  // Also runs when the kept page is shown again.
  useLayoutEffect(() => {
    if (host.current) host.current.scrollLeft = middleOf(date);
  }, [today]); // eslint-disable-line react-hooks/exhaustive-deps
  const shown = useRef(date);
  useEffect(() => {
    if (shown.current === date) return;
    shown.current = date;
    glideTo(middleOf(date));
  }, [date]); // eslint-disable-line react-hooks/exhaustive-deps
  const deadlines = deadlinesByDay(data, tasks);
  const drawn = weeks.getVirtualItems();
  return (
    <section className="todaySection" data-today-section="days">
      <header>
        <h2>{t("today.dayByDay")}</h2>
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
          className="textButton"
          onClick={() =>
            date === today ? glideTo(middleOf(today)) : choose(today)
          }
        >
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
  const { today, date: chosen, choose, locale } = shared;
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
              date === chosen && "chosen",
            )}
            aria-label={formatJst(date, locale, {
              date: true,
              weekday: "long",
            })}
          >
            <UiButton
              className="stripPick"
              aria-pressed={date === chosen}
              onClick={() => choose(date)}
            >
              {t(date === today ? "common.today" : label)}{" "}
              {Number(date.slice(5, 7))}/{Number(date.slice(8))}
            </UiButton>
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
  hideAssignment,
}: Pick<Shared, "sessions" | "openTask" | "hideAssignment"> & {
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
    <ContextMenu
      key={item.assignment.id}
      actions={workActions(item.assignment.id, hideAssignment)}
    >
      <UiButton
        className={cx("stripDue", item.tone, own && "own")}
        style={{ "--course": item.color } as CSSProperties}
        title={[item.assignment.title, item.course].filter(Boolean).join(" · ")}
        onClick={() => openTask(item.assignment.id)}
      >
        <b>{item.assignment.title}</b>
        <small>{t("today.dueAt", { time: clockLabel(item.time) })}</small>
      </UiButton>
    </ContextMenu>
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
