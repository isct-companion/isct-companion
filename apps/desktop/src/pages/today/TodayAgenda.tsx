import { zoomFrom } from "../../components/timetable/course-zoom";
import { CalendarCheck } from "lucide-react";
import { useState } from "react";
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
/** Rows shown before a list folds behind "+N more". */
const CLASS_ROWS = 6;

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
  const [allClasses, setAllClasses] = useState(false);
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
  const more = (hidden: number, expanded: boolean, toggle: () => void) =>
    hidden > 0 || expanded ? (
      <UiButton className="textButton moreToggle" onClick={toggle}>
        {expanded
          ? t("common.showLess")
          : t("common.countMore", { count: hidden })}
      </UiButton>
    ) : null;
  return (
    <section className="todaySection" data-today-section="classes">
      <header>
        <h2>{t("common.schedule", { context: "today" })}</h2>
      </header>
      {scheduleLoading ? (
        <Skeleton count={3} />
      ) : (
        <div
          className={`dayAgenda${scheduleReveal ? ` ${scheduleReveal}` : ""}`}
        >
          {(allClasses ? rows : rows.slice(0, CLASS_ROWS)).map(
            ({ occurrence, status, highlighted }) =>
              row(
                occurrence,
                status ? t(agendaLabel[status]) : "",
                highlighted,
              ),
          )}
          {rows.length > CLASS_ROWS &&
            more(allClasses ? 0 : rows.length - CLASS_ROWS, allClasses, () =>
              setAllClasses((value) => !value),
            )}
          {!rows.length && (
            <EmptyState compact icon={CalendarCheck}>
              {t("today.nothingScheduledToday")}
            </EmptyState>
          )}
          {nextClass &&
            row(
              nextClass,
              t("today.next"),
              true,
              nextClass.date === addDays(todayIso, 1)
                ? t("common.tomorrow")
                : formatJst(nextClass.date, data.settings.locale, {
                    date: true,
                    weekday: "short",
                  }),
            )}
        </div>
      )}
    </section>
  );
}
