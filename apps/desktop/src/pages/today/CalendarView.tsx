import { ChevronLeft, ChevronRight, MapPin } from "lucide-react";
import { TitleRow } from "../../components/TitleRow";
import { useState, type CSSProperties, type ReactNode } from "react";
import { ErrorBanner, Paper, Input, Skeleton } from "../../components/ui";
import { UiButton } from "../../components/ui";
import {
  WeekTimetable,
  blockHalves,
  type Block,
  type BlockAction,
} from "../../components/timetable/timetable";
import { agendaColumns } from "../../components/timetable/workspace";
import { cropAxis } from "../../lib/timetable-layout";
import {
  useScheduleQuery,
  type TimetablePage,
} from "../../platform/core-query";
import { useClock } from "../../platform/use-clock";
import {
  addCivilDays,
  civilWeekday,
  formatDay,
  jstClock,
  tokyoDate,
} from "../../lib/civil-date";
import type { Workspace } from "../../lib/model";
import { ClassRoomEditor } from "./ClassRoomEditor";
import { useTodayAgenda } from "./use-today-agenda";
import { t } from "../../i18n";

/** Date navigation is independent of the quarter used for course planning. */
export function CalendarView({
  data,
  open,
  openTask,
  mark,
  titleStart,
}: {
  data: Workspace;
  /** Opens an assignment from the deadline row. */
  openTask: (assignmentId: string) => void;
  /** Back, Forward and Today's button, once Today is folded away and the
   * calendar is the first column. */
  titleStart?: ReactNode;
  open: (block: Block) => void;
  /** Marks one session; absent when the workspace is read-only. */
  mark?: (block: Block, as: "exam" | "quiz" | "cancelled" | "class") => void;
}) {
  const [roomOf, setRoomOf] = useState<Block>();
  // Personal items open their own editor, exactly as a click does; a session
  // Core gives a mark takes one. The marks are exclusive: choosing the checked
  // one again makes the session a plain class, and Core keeps no mark when
  // its sources already say so.
  const actionsFor = (block: Block): BlockAction[] => {
    if (!mark) return [];
    if (block.kind === "event")
      return [{ label: t("common.edit"), run: () => open(block) }];
    const state = block.mark;
    if (!state) return [];
    const marks: BlockAction[] = (
      [
        ["exam", t("common.markAsExam")],
        ["quiz", t("common.markAsQuiz")],
        ["cancelled", t("common.markAsCancelled")],
      ] as const
    ).map(([as, label]) => ({
      label,
      current: state === as,
      section: t("timetable.thisLesson"),
      run: () => mark(block, state === as ? "class" : as),
    }));
    return block.roomEditable
      ? [
          ...marks,
          {
            label: t("timetable.changeRoom"),
            icon: MapPin,
            run: () => setRoomOf(block),
          },
        ]
      : marks;
  };
  // The today column and the now line come from one clock instant.
  const now = useClock();
  const today = tokyoDate(new Date(now));
  const [anchor, setAnchor] = useState<string>();
  // Which way the last step went: the grid slides in from that side.
  const [slide, setSlide] = useState(0);
  const step = (next: string | undefined, direction: number) => {
    setSlide(direction);
    setAnchor(next);
  };
  const date = anchor ?? today;
  const from = addCivilDays(date, 1 - civilWeekday(date));
  const view = useScheduleQuery<TimetablePage[]>({
    kind: "timetableWeeks",
    monday: from,
    reach: 0,
  });
  const week = view.value?.[0];
  const visibleFrom = week?.monday ?? from;
  const visibleTo = week?.agendas.at(-1)?.date ?? addCivilDays(from, 6);
  // The class on now, or next, as Core's Today names it: outlined in the
  // week that holds it.
  const agenda = useTodayAgenda(null, true).value;
  const current =
    agenda?.today === today
      ? agenda.rows.find((row) => row.highlighted)
      : undefined;
  const lead =
    current?.occurrence ??
    (agenda?.today === today ? agenda.nextClass : undefined);
  const leadKeys = new Set(
    lead ? blockHalves(lead as Block).map(({ block }) => block.key) : [],
  );
  // The work still open, by the day it is due: a row of course-coloured
  // titles in each day's header, so the week shows where work gathers.
  const groups = agenda?.tasks.today;
  const dueByDay = new Map<
    string,
    { id: string; title: string; time: string; color?: string; late: boolean }[]
  >();
  for (const id of [
    ...(groups?.pastRecentIds ?? []),
    ...(groups?.pinnedIds ?? []),
    ...(groups?.dueTodayIds ?? []),
    ...(groups?.dueTomorrowIds ?? []),
    ...(groups?.dueThisWeekIds ?? []),
    ...(groups?.dueNextWeekIds ?? []),
    ...(groups?.laterIds ?? []),
  ]) {
    const deadline = agenda?.tasks.deadlines?.[id];
    const assignment = data.assignments.find((item) => item.id === id);
    if (!deadline || !assignment) continue;
    const day = tokyoDate(new Date(deadline.at));
    if (dueByDay.get(day)?.some((item) => item.id === id)) continue;
    dueByDay.set(day, [
      ...(dueByDay.get(day) ?? []),
      {
        id,
        title: assignment.title,
        time: jstClock(new Date(deadline.at)).replace(/^0/, ""),
        color: data.courses.find((course) => course.id === assignment.courseId)
          ?.color,
        late: deadline.state === "overdue",
      },
    ]);
  }
  for (const items of dueByDay.values())
    items.sort((a, b) => a.time.localeCompare(b.time));
  const columns = agendaColumns(week?.agendas ?? [], today);
  // Only the hours the week's classes use, so the grid stays small.
  const axis =
    week?.axis &&
    cropAxis(
      week.axis,
      columns.flatMap((column) =>
        column.blocks.map((block) => ({
          start: block.grid?.startTime ?? block.startTime,
          end: block.grid?.endTime ?? block.endTime,
        })),
      ),
    );
  return (
    <section className="calendarWorkspace" aria-label={t("today.calendar")}>
      <TitleRow className="calendarTitle">
        {titleStart}
        <h1>{t("today.calendar")}</h1>
      </TitleRow>
      {/* Stepping through weeks is the calendar's own tool: it sits on the
          calendar, under the title row. */}
      <div className="calendarBar paneToolbar">
        <div className="toolPill">
          <UiButton
            aria-label={t("today.previousWeek")}
            onClick={() => step(addCivilDays(date, -7), -1)}
          >
            <ChevronLeft size={14} strokeWidth={1.75} aria-hidden />
          </UiButton>
          <span className="calendarRange toolPillLabel">
            {formatDay(visibleFrom, data.settings.locale)} –{" "}
            {formatDay(visibleTo, data.settings.locale)}
          </span>
          <UiButton
            aria-label={t("today.nextWeek")}
            onClick={() => step(addCivilDays(date, 7), 1)}
          >
            <ChevronRight size={14} strokeWidth={1.75} aria-hidden />
          </UiButton>
        </div>
        <UiButton
          className="toolPill toolPillButton"
          onClick={() => step(undefined, Math.sign(today.localeCompare(date)))}
        >
          {t("common.thisWeek")}
        </UiButton>
        <Input
          type="date"
          aria-label={t("common.date")}
          value={date}
          onChange={(event) =>
            event.target.value &&
            step(
              event.target.value,
              Math.sign(event.target.value.localeCompare(date)),
            )
          }
        />
      </div>
      <Paper className="ttCard">
        {view.pending && !view.value ? (
          <Skeleton shape="week" />
        ) : !view.value && view.error ? (
          <ErrorBanner onRetry={view.retry} title={view.error}>
            {t("today.scheduleLoadFailed")}
          </ErrorBanner>
        ) : (
          <div
            key={from}
            className={`weekPane${slide ? " weekSlide" : ""}`}
            style={{ "--slide": slide } as React.CSSProperties}
          >
            <WeekTimetable
              days={columns}
              axis={axis}
              compact
              headExtra={(column) => {
                const items = column.date ? dueByDay.get(column.date) : [];
                return items?.length ? (
                  <span className="ttDue">
                    {items.map((item) => (
                      <UiButton
                        key={item.id}
                        className={item.late ? "ttDueItem late" : "ttDueItem"}
                        style={{ "--course": item.color } as CSSProperties}
                        title={`${item.time} ${item.title}`}
                        onClick={() => openTask(item.id)}
                      >
                        <time>{item.time}</time>
                        <span>{item.title}</span>
                      </UiButton>
                    ))}
                  </span>
                ) : null;
              }}
              onSelect={open}
              leadKeys={leadKeys}
              actionsFor={actionsFor}
              now={now}
              zoom
            />
          </div>
        )}
      </Paper>
      {roomOf && (
        <ClassRoomEditor
          key={roomOf.key}
          block={roomOf}
          close={() => setRoomOf(undefined)}
        />
      )}
    </section>
  );
}
