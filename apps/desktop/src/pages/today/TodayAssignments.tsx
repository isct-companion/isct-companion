import { DueChip } from "../../components/DueChip";
import { openGroups } from "../../components/assignments/AssignmentGroupList";
import { EmptyState, Skeleton, UiButton } from "../../components/ui";
import { t } from "../../i18n";
import { assignmentRowStatus, submissionLabel } from "../../lib/academic";
import type { Assignment, Workspace } from "../../lib/model";
import type { TaskView } from "../../platform/core-query";

/** The rows the fixed area holds; the full list has the rest. */
const NEAREST = 2;

/** The nearest deadlines, whatever day the timeline shows. */
export function TodayAssignments({
  data,
  tasks,
  openTask,
  hideAssignment,
  openAssignments,
}: {
  data: Workspace;
  /** Absent while Core's first answer loads. */
  tasks?: TaskView;
  openTask: (assignmentId: string) => void;
  hideAssignment: (assignmentId: string) => void;
  /** Lectures' full assignment list. */
  openAssignments: () => void;
}) {
  const byId = new Map(data.assignments.map((item) => [item.id, item]));
  const due = openGroups(tasks?.today).flatMap(({ ids }) =>
    ids.flatMap((id) => byId.get(id) ?? []),
  );
  const more = due.length - NEAREST;
  const row = (assignment: Assignment) => {
    const course = data.courses.find((item) => item.id === assignment.courseId);
    const deadline = tasks?.deadlines?.[assignment.id];
    const state = tasks?.states?.[assignment.id];
    const { submitted, tone } = assignmentRowStatus(state, deadline);
    return (
      <div className={`dueRow${tone}`} key={assignment.id}>
        <i style={{ background: course?.color ?? "var(--muted)" }} />
        <UiButton
          className="dueAssignment"
          onClick={() => openTask(assignment.id)}
        >
          <span>
            <b>{assignment.title}</b>
            <small>
              {course?.title ?? "LMS"} · {submissionLabel(assignment, t, state)}
            </small>
          </span>
          {deadline && (
            <DueChip
              due={deadline}
              submitted={submitted}
              locale={data.settings.locale}
            />
          )}
        </UiButton>
        <UiButton
          className="textButton dueHide"
          onClick={() => hideAssignment(assignment.id)}
        >
          {t("common.hide")}
        </UiButton>
      </div>
    );
  };
  return (
    <section
      className="todaySection dueSection"
      data-today-section="assignments"
    >
      <header>
        <h2>{t("today.upcomingDeadlines")}</h2>
        <UiButton className="textButton" onClick={openAssignments}>
          {t("common.allAssignments")} ›
        </UiButton>
      </header>
      {!tasks ? (
        <Skeleton count={NEAREST} />
      ) : due.length ? (
        <div className="dueList">{due.slice(0, NEAREST).map(row)}</div>
      ) : (
        <EmptyState compact>{t("today.nothingDueThisWeek")}</EmptyState>
      )}
      {more > 0 && (
        <UiButton className="textButton dueMore" onClick={openAssignments}>
          {t("common.countMore", { count: more })}
        </UiButton>
      )}
    </section>
  );
}
