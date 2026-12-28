import { CalendarDays, ChevronLeft, ChevronRight, MapPin } from "lucide-react";
import { TitleRow } from "../../components/TitleRow";
import { useState, type CSSProperties, type ReactNode } from "react";
import {
  Paper,
  Popover,
  Group,
  Button,
  Tooltip,
  UnstyledButton,
} from "@mantine/core";
import { ErrorBanner, Skeleton, IconButton } from "../../components/ui";
import {
  CLOCK,
  WeekTimetable,
  blockHalves,
  type Block,
  type BlockAction,
} from "../../components/timetable/timetable";
import { agendaColumns } from "../../components/timetable/workspace";
import { useScheduleQuery } from "../../platform/core-query";
import { useClock } from "../../platform/use-clock";
import {
  addCivilDays,
  civilWeekday,
  formatDay,
  jstClock,
  tokyoDate,
} from "../../lib/civil-date";
import { attentionOrder } from "../../lib/academic";
import { withoutIdleEvening } from "../../lib/timetable-layout";
import type { Workspace } from "../../lib/model";
import { MonthCalendar } from "../../components/MonthCalendar";
import { ClassRoomEditor } from "./ClassRoomEditor";
import { useTodayAgenda } from "./use-today-agenda";
import { t } from "../../i18n";
import styles from "./today.module.scss";
import clsx from "clsx";
import timetable from "../../components/timetable/timetable.module.scss";

/** Date navigation is independent of the quarter used for course planning. */
export function CalendarView({
  data,
  open,
  openTask,
  mark,
  feed,
}: {
  data: Workspace;
  /** Opens an assignment from the row of work due. */
  openTask: (assignmentId: string) => void;
  /** What is new, under the week; the two share the column's height. */
  feed?: ReactNode;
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
  const [picking, setPicking] = useState(false);
  // Which way the last step went: the grid slides in from that side.
  const [slide, setSlide] = useState(0);
  const step = (next: string | undefined, direction: number) => {
    setSlide(direction);
    setAnchor(next);
  };
  const date = anchor ?? today;
  const from = addCivilDays(date, 1 - civilWeekday(date));
  const view = useScheduleQuery({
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
  // The work still open, by the day it is due: course-coloured titles under
  // each day, where a deadline late in the evening is looked for.
  const dueByDay = new Map<
    string,
    {
      id: string;
      title: string;
      /** The instant it is due, as Core stores it. */
      at: number;
      time: string;
      color?: string;
      late: boolean;
    }[]
  >();
  for (const id of attentionOrder(agenda?.tasks.today)) {
    const deadline = agenda?.tasks.deadlines?.[id];
    const assignment = data.assignments.find((item) => item.id === id);
    if (!deadline || !assignment) continue;
    const day = tokyoDate(new Date(deadline.at));
    dueByDay.set(day, [
      ...(dueByDay.get(day) ?? []),
      {
        id,
        title: assignment.title,
        at: Date.parse(deadline.at),
        time: jstClock(new Date(deadline.at)).replace(/^0/, ""),
        color: data.courses.find((course) => course.id === assignment.courseId)
          ?.color,
        late: deadline.state === "overdue",
      },
    ]);
  }
  for (const items of dueByDay.values()) items.sort((a, b) => a.at - b.at);
  const columns = agendaColumns(week?.agendas ?? [], today);
  const axis =
    week &&
    withoutIdleEvening(
      week.axis,
      columns
        .flatMap((column) =>
          column.blocks.map((block) => block.grid?.endTime ?? block.endTime),
        )
        .filter((end) => CLOCK.test(end)),
    );
  const dueRows = Math.max(
    0,
    ...columns.map(({ date }) => (date && dueByDay.get(date)?.length) || 0),
  );
  return (
    <section
      className={styles.calendarWorkspace}
      aria-label={t("today.calendar")}
      style={
        {
          "--axis-rows": axis?.length ?? 0,
          "--due-rows": dueRows,
        } as CSSProperties
      }
    >
      <TitleRow className={styles.calendarTitle}>
        <div className={styles.calendarBar}>
          <Popover
            opened={picking}
            onChange={setPicking}
            position="bottom-start"
            withRoles={false}
          >
            <Popover.Target>
              <Group variant="tools">
                <IconButton
                  variant="tool"
                  label={t("today.previousWeek")}
                  onClick={() => step(addCivilDays(date, -7), -1)}
                >
                  <ChevronLeft aria-hidden />
                </IconButton>
                {/* The week shown is also where another date is picked. */}
                <Tooltip label={t("today.goToDate")}>
                  <Button
                    variant="tool"
                    color="ink"
                    leftSection={
                      <CalendarDays size={14} strokeWidth={1.75} aria-hidden />
                    }
                    aria-haspopup="dialog"
                    aria-expanded={picking}
                    onClick={() => setPicking(!picking)}
                  >
                    {formatDay(visibleFrom, data.settings.locale)} –{" "}
                    {formatDay(visibleTo, data.settings.locale)}
                  </Button>
                </Tooltip>
                <IconButton
                  variant="tool"
                  label={t("today.nextWeek")}
                  onClick={() => step(addCivilDays(date, 7), 1)}
                >
                  <ChevronRight aria-hidden />
                </IconButton>
                {from !== addCivilDays(today, 1 - civilWeekday(today)) && (
                  <Button
                    variant="tool"
                    color="accent"
                    onClick={() =>
                      step(undefined, Math.sign(today.localeCompare(date)))
                    }
                  >
                    {t("today.backToThisWeek")}
                  </Button>
                )}
              </Group>
            </Popover.Target>
            <Popover.Dropdown role="dialog" aria-label={t("today.goToDate")}>
              <MonthCalendar
                from={visibleFrom}
                to={visibleTo}
                today={today}
                locale={data.settings.locale}
                onPick={(next) => {
                  setPicking(false);
                  step(next, Math.sign(next.localeCompare(date)));
                }}
              />
            </Popover.Dropdown>
          </Popover>
        </div>
      </TitleRow>
      <Paper className={clsx(timetable.ttCard, styles.ttCard)}>
        {view.pending && !view.value ? (
          <Skeleton shape="week" />
        ) : !view.value && view.error ? (
          <ErrorBanner onRetry={view.retry} title={view.error}>
            {t("today.scheduleLoadFailed")}
          </ErrorBanner>
        ) : (
          <div
            key={from}
            className={clsx(styles.weekPane, slide && styles.weekSlide)}
            style={{ "--slide": slide } as React.CSSProperties}
          >
            <WeekTimetable
              days={columns}
              axis={axis}
              compact
              foot={
                dueRows > 0
                  ? {
                      label: t("lms.due"),
                      cell: (column) =>
                        (column.date
                          ? dueByDay.get(column.date)
                          : undefined
                        )?.map((item) => (
                          <UnstyledButton
                            key={item.id}
                            className={clsx(
                              item.late
                                ? [styles.ttDueItem, styles.late]
                                : styles.ttDueItem,
                            )}
                            style={{ "--course": item.color } as CSSProperties}
                            title={`${item.time} ${item.title}`}
                            onClick={() => openTask(item.id)}
                          >
                            <time>{item.time}</time>
                            <span>{item.title}</span>
                          </UnstyledButton>
                        )),
                    }
                  : undefined
              }
              onSelect={open}
              leadKeys={leadKeys}
              actionsFor={actionsFor}
              now={now}
              zoom
            />
          </div>
        )}
      </Paper>
      {feed}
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
