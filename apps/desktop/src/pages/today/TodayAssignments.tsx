import { DueChip } from "../../components/DueChip";
import { assignmentRowStatus, submissionLabel } from "../../lib/academic";
import { t } from "../../i18n";
import { ContextMenu, UiButton, Skeleton } from "../../components/ui";
import { type Assignment, type Workspace } from "../../lib/model";
import { AssignmentGroupList } from "../../components/assignments/AssignmentGroupList";
import { type TaskView } from "../../platform/core-query";
import {
  customDeadlineLabel,
  customDeadlineMenu,
  openCustomDeadline,
  type CustomDeadlineActions,
} from "../../components/assignments/custom-deadlines";

const DUE_ROWS = 8;

export function TodayAssignments({
  data,
  taskView,
  tasksLoading,
  tasksReveal,
  selection,
  openTask,
  hideAssignment,
  openAssignments,
  deadlines,
}: {
  data: Workspace;
  taskView?: TaskView;
  tasksLoading: boolean;
  tasksReveal?: string;
  selection?: { assignmentId?: string };
  openTask: (assignmentId: string) => void;
  hideAssignment: (assignmentId: string) => void;
  openAssignments?: () => void;
  /** The person's own deadlines; absent where nothing may change. */
  deadlines?: CustomDeadlineActions;
}) {
  const groups = taskView?.today;
  const byAssignment = new Map(data.assignments.map((item) => [item.id, item]));
  const row = (assignment: Assignment) => {
    const course = data.courses.find(
      (item) => item.id === assignment.courseId && !item.deletedAt,
    );
    const due = taskView?.deadlines?.[assignment.id];
    const state = taskView?.states?.[assignment.id];
    const { submitted, tone } = assignmentRowStatus(state, due);
    return (
      <ContextMenu
        key={assignment.id}
        actions={
          assignment.custom && deadlines
            ? customDeadlineMenu(assignment, deadlines, {
                hide: hideAssignment,
              })
            : []
        }
      >
        <div className={`dueRow${tone}`}>
          <i style={{ background: course?.color ?? "var(--muted)" }} />
          <UiButton
            className={`dueAssignment${selection?.assignmentId === assignment.id ? " selected" : ""}`}
            aria-current={
              selection?.assignmentId === assignment.id ? "true" : undefined
            }
            onClick={() => openTask(assignment.id)}
          >
            <span>
              <b>{assignment.title}</b>
              <small>
                {course?.title ?? "LMS"} ·{" "}
                {submissionLabel(assignment, t, state)}
              </small>
            </span>
            {due && (
              <DueChip
                due={due}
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
      </ContextMenu>
    );
  };
  const otherRow = (assignment: Assignment) => {
    const course = data.courses.find(
      (item) => item.id === assignment.courseId && !item.deletedAt,
    );
    const due = taskView?.deadlines?.[assignment.id];
    const { submitted, tone } = assignmentRowStatus(
      taskView?.states?.[assignment.id],
      due,
    );
    return (
      <ContextMenu
        key={assignment.id}
        actions={
          deadlines
            ? customDeadlineMenu(assignment, deadlines, { other: true })
            : []
        }
      >
        <div className={`dueRow${tone}`}>
          <i style={{ background: course?.color ?? "var(--muted)" }} />
          <UiButton
            className="dueAssignment"
            title={assignment.sourceUrl}
            disabled={!deadlines}
            onClick={() =>
              deadlines && openCustomDeadline(assignment, deadlines)
            }
          >
            <span>
              <b>{assignment.title}</b>
              <small>{customDeadlineLabel(assignment, course)}</small>
            </span>
            {due && (
              <DueChip
                due={due}
                submitted={submitted}
                locale={data.settings.locale}
              />
            )}
          </UiButton>
          {deadlines && (
            <UiButton
              className="textButton dueHide"
              onClick={() => deadlines.finish(assignment)}
            >
              {t("common.done")}
            </UiButton>
          )}
        </div>
      </ContextMenu>
    );
  };
  const other = taskView?.other;
  const otherCount = Object.values(other ?? {}).flat().length;
  // What is still to do: open coursework ahead of its deadline, as Core
  // counts it, and every その他 deadline, which leaves once completed.
  const pendingCount = (taskView?.pendingIds.length ?? 0) + otherCount;
  const reveal = `dueList${tasksReveal ? ` ${tasksReveal}` : ""}`;
  // 締切: the quarter's 課題 always, then その他, the person's deadlines of no
  // course, only while there is one.
  return (
    <section
      className="todaySection dueSection"
      data-today-section="assignments"
    >
      <header>
        <h2>{t("today.deadlines")}</h2>
        <span>
          {pendingCount
            ? t("today.countActive", { count: pendingCount })
            : t("today.allClear")}
        </span>
        {deadlines && (
          <UiButton className="textButton" onClick={() => deadlines.add()}>
            + {t("assignments.addDeadline")}
          </UiButton>
        )}
      </header>
      {tasksLoading ? (
        <Skeleton count={3} />
      ) : (
        <>
          <div className="dueKind">
            <header>
              <h3>{t("common.assignments")}</h3>
              {openAssignments && (
                <UiButton className="textButton" onClick={openAssignments}>
                  {t("common.allAssignments")} ›
                </UiButton>
              )}
            </header>
            <div className={reveal}>
              <AssignmentGroupList
                groups={groups}
                assignments={byAssignment}
                row={row}
                upcomingLimit={DUE_ROWS}
                pastLabel={t("today.missed")}
                empty={t("today.nothingDueThisWeek")}
              />
            </div>
          </div>
          {otherCount > 0 && (
            <div className="dueKind">
              <header>
                <h3>{t("today.otherDeadlines")}</h3>
              </header>
              <div className={reveal}>
                <AssignmentGroupList
                  groups={other}
                  assignments={byAssignment}
                  row={otherRow}
                  // Nothing is handed in here, so a past one is overdue,
                  // not missed.
                  pastLabel={t("common.overdue")}
                />
              </div>
            </div>
          )}
        </>
      )}
    </section>
  );
}
