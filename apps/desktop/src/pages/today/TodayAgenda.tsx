import { zoomFrom } from "../../components/timetable/course-zoom";
import { CalendarCheck } from "lucide-react";
import { t } from "../../i18n";
import { periodsLabel } from "../../lib/periods";
import { UiButton, EmptyState, Skeleton, Tag } from "../../components/ui";
import { type PersonalEvent, type Workspace } from "../../lib/model";
import { addCivilDays as addDays, formatJst } from "../../lib/civil-date";
import "./today.css";
import type {
  AgendaRow,
  AgendaStatus,
  Occurrence,
} from "../../generated/persistence";

const agendaLabel = {
  earlier: "common.earlier",
  now: "common.now",
  next: "today.next",
  later: "common.later",
} as const satisfies Record<AgendaStatus, Parameters<typeof t>[0]>;

const timeLabel = (value: string) => value.replace(/^0/, "");
/** The class on now, or next, as one compact row at the head of Today's
 * column. The week calendar beside it shows the rest of the day. */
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
  // One row for today's blocks and the card for the next day's: the time
  // column holds only the start time (and the day, on that card), so an
  // exam's kind and slot go in the detail line under the title.
  const row = (
    block: Occurrence,
    state: string,
    focus: boolean,
    day?: string,
  ) => {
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
      <UiButton
        className={`dayAgendaRow ${block.kind}${focus ? " focus" : ""}${day ? " nextClass" : ""}${selected(block) ? " selected" : ""}${block.conflict ? " conflict" : ""}`}
        aria-current={selected(block) ? "true" : undefined}
        style={{ "--course": block.color } as React.CSSProperties}
        disabled={block.kind === "event" && !openEvent}
        onClick={(event) => openBlock(block, event.currentTarget)}
        key={block.key}
      >
        <span className="agendaState">{state}</span>
        <time>
          {day && <small>{day}</small>}
          {timeLabel(block.startTime)}
        </time>
        <span className="agendaLine" aria-hidden="true" />
        <span className="agendaCourse">
          <b>{block.title}</b>
          <small>
            {exam && (
              <Tag tone="course" variant={block.quiz ? "outline" : "solid"}>
                {t(block.quiz ? "common.quiz" : "common.exam")}
              </Tag>
            )}
            {detail || (exam ? "" : "—")}
          </small>
        </span>
      </UiButton>
    );
  };
  const current = rows.find((item) => item.highlighted);
  const lead = current?.occurrence ?? nextClass ?? undefined;
  return (
    <section
      className="todaySection todayNext"
      data-today-section="classes"
      aria-label={t("today.nextClass")}
    >
      {scheduleLoading ? (
        <Skeleton count={1} />
      ) : lead ? (
        <div
          className={`dayAgenda${scheduleReveal ? ` ${scheduleReveal}` : ""}`}
        >
          {row(
            lead,
            t(agendaLabel[current?.status ?? "next"]),
            true,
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
        <EmptyState compact icon={CalendarCheck}>
          {t("widget.noClasses")}
        </EmptyState>
      )}
    </section>
  );
}
