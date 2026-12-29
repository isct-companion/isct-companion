import { zoomFrom } from "../../features/timetable/course-zoom";
import { CalendarCheck, ChevronRight } from "lucide-react";
import { t } from "../../i18n";
import { periodsLabel } from "../../lib/periods";
import { Badge, EmptyState, Stack, Text, UnstyledButton } from "@mantine/core";
import { Skeleton } from "../../components/ui";
import { type PersonalEvent, type Workspace } from "../../lib/model";
import { addCivilDays as addDays, formatJst } from "../../lib/civil-date";
import { CourseMark } from "../../features/courses/CourseRow";
import courseHueStyles from "../../features/courses/course-hue.module.scss";
import styles from "./today.module.scss";
import type {
  AgendaRow,
  AgendaStatus,
  Occurrence,
} from "../../generated/persistence";
import clsx from "clsx";

const agendaLabel = {
  earlier: "common.earlier",
  now: "common.now",
  next: "today.next",
  later: "common.later",
} as const satisfies Record<AgendaStatus, Parameters<typeof t>[0]>;

const timeLabel = (value: string) => value.replace(/^0/, "");
/** The class on now, or next, as one tinted card over the work. */
export function TodayAgenda({
  data,
  rows = [],
  nextClass,
  todayIso,
  scheduleLoading,
  open,
  openExam,
  openEvent,
}: {
  data: Workspace;
  rows?: AgendaRow[];
  nextClass?: Occurrence | null;
  todayIso: string;
  scheduleLoading: boolean;

  open: (
    courseId: string,
    tab?: "assignments",
    context?: { date: string; startTime: string; endTime: string },
  ) => void;
  openExam?: (key: string, term: string) => void;
  /** Absent when the workspace is read-only: personal rows then do nothing,
   * so they take no press. */
  openEvent?: (event: PersonalEvent) => void;
}) {
  const openBlock = (block: Occurrence, button: HTMLButtonElement) => {
    if (block.kind === "event") {
      const event = data.events.find((item) => item.id === block.id);
      if (event) openEvent?.(event);
    } else if (block.kind === "exam") {
      // An exam opens on Lecture Desk's exam view; without its term it
      // opens its course, never a lecture under the exam's own id.
      if (block.termId && openExam) openExam(block.key, block.termId);
      else if (block.courseId)
        open(block.courseId, undefined, {
          date: block.date,
          startTime: block.startTime,
          endTime: block.endTime,
        });
    } else {
      if (block.kind === "course") zoomFrom(button);
      open(block.id, undefined, {
        date: block.date,
        startTime: block.startTime,
        endTime: block.endTime,
      });
    }
  };

  // The time column holds only the start time (and the day, unless it is
  // today), so an exam's kind and slot go in the detail line under the title.
  const card = (block: Occurrence, state: string, day?: string) => {
    const inert = block.kind === "event" && !openEvent;
    const exam = block.kind === "exam";
    const detail = [
      block.roomLabel || block.subtitle,
      exam ? periodsLabel(block.periods) : undefined,
      block.conflictWith?.length
        ? t("today.overlapsCourses", {
            courses: block.conflictWith.join(", "),
          })
        : "",
    ]
      .filter(Boolean)
      .join(" · ");
    return (
      <UnstyledButton
        className={clsx(styles.dayAgendaRow, courseHueStyles.courseHue)}
        style={{ "--course": block.color } as React.CSSProperties}
        disabled={inert}
        onClick={(event) => openBlock(block, event.currentTarget)}
      >
        <span className={styles.agendaState}>{state}</span>
        <time>
          {day && <small>{day}</small>}
          {timeLabel(block.startTime)}
        </time>
        <CourseMark />
        <Stack component="span" gap="space2" miw={0}>
          <Text component="b" fw={700} lh="normal" truncate>
            {block.title}
          </Text>
          <Text
            component="small"
            size="xs"
            lh="normal"
            c={block.conflict ? "danger" : "muted"}
            truncate
          >
            {exam && (
              <Badge
                className={styles.agendaTag}
                color="course"
                variant={block.quiz ? "outline" : "filled"}
              >
                {t(block.quiz ? "common.quiz" : "common.exam")}
              </Badge>
            )}
            {detail || (exam ? "" : "—")}
          </Text>
        </Stack>
        {!inert && <ChevronRight size={16} aria-hidden />}
      </UnstyledButton>
    );
  };
  const current = rows.find((item) => item.highlighted);
  const lead = current?.occurrence ?? nextClass ?? undefined;
  return (
    <section data-today-section="classes" aria-label={t("today.nextClass")}>
      {scheduleLoading ? (
        <Skeleton count={1} />
      ) : lead ? (
        card(
          lead,
          t(agendaLabel[current?.status ?? "next"]),
          lead.date === todayIso
            ? undefined
            : lead.date === addDays(todayIso, 1)
              ? t("common.tomorrow")
              : formatJst(lead.date, data.settings.locale, {
                  date: true,
                  weekday: "short",
                }),
        )
      ) : (
        <EmptyState
          size="sm"
          icon={<CalendarCheck />}
          description={t("widget.noClasses")}
        />
      )}
    </section>
  );
}
