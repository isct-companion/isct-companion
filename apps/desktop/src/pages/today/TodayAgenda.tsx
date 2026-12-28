import { zoomFrom } from "../../components/timetable/course-zoom";
import { CalendarCheck, ChevronRight } from "lucide-react";
import { t } from "../../i18n";
import { periodsLabel } from "../../lib/periods";
import { EmptyState, Badge, UnstyledButton } from "@mantine/core";
import { Skeleton } from "../../components/ui";
import { type PersonalEvent, type Workspace } from "../../lib/model";
import { addCivilDays as addDays, formatJst } from "../../lib/civil-date";
import courseHueStyles from "../../components/courses/course-hue.module.scss";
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
  scheduleReveal,
  selection,
  open,
  openExam,
  openEvent,
}: {
  data: Workspace;
  rows?: AgendaRow[];
  nextClass?: Occurrence | null;
  todayIso: string;
  scheduleLoading: boolean;
  scheduleReveal?: string;
  selection?: { courseId: string; assignmentId?: string };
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
  const selected = (block: Occurrence) =>
    selection?.courseId === block.id && !selection.assignmentId;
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
        className={clsx(
          styles.dayAgendaRow,
          courseHueStyles.courseHue,
          styles[block.kind],
          block.conflict && styles.conflict,
        )}
        aria-current={selected(block) ? "true" : undefined}
        style={{ "--course": block.color } as React.CSSProperties}
        disabled={inert}
        onClick={(event) => openBlock(block, event.currentTarget)}
        key={block.key}
      >
        <span className={styles.agendaState}>{state}</span>
        <time>
          {day && <small>{day}</small>}
          {timeLabel(block.startTime)}
        </time>
        <span className={styles.agendaLine} aria-hidden="true" />
        <span className={styles.agendaCourse}>
          <b>{block.title}</b>
          <small>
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
          </small>
        </span>
        {!inert && <ChevronRight size={16} strokeWidth={1.75} aria-hidden />}
      </UnstyledButton>
    );
  };
  const current = rows.find((item) => item.highlighted);
  const lead = current?.occurrence ?? nextClass ?? undefined;
  return (
    <section
      className={styles.todayNext}
      data-today-section="classes"
      aria-label={t("today.nextClass")}
    >
      {scheduleLoading ? (
        <Skeleton count={1} />
      ) : lead ? (
        <div className={scheduleReveal}>
          {card(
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
          )}
        </div>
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
