import { EyeOff } from "lucide-react";
import type { CSSProperties } from "react";
import { DueChip } from "../../components/DueChip";
import { assignmentRowStatus, submissionLabel } from "../../lib/academic";
import { t } from "../../i18n";
import {
  ContextMenu,
  EmptyState,
  Skeleton,
  UiButton,
  cx,
} from "../../components/ui";
import { type Assignment, type Workspace } from "../../lib/model";
import { type TaskView } from "../../platform/core-query";

/** Cards shown before the rest go behind "All assignments". */
const CARDS = 6;

/** The work to hand in as a stack of cards, a piece of work each: what is
 * missed first, then Core's groups nearest first. The week calendar beside
 * it shows the day each is due; these say what to do first. */
export function TodayAssignments({
  data,
  taskView,
  tasksLoading,
  tasksReveal,
  selection,
  openTask,
  hideAssignment,
  openAssignments,
}: {
  data: Workspace;
  taskView?: TaskView;
  tasksLoading: boolean;
  tasksReveal?: string;
  selection?: { assignmentId?: string };
  openTask: (assignmentId: string) => void;
  hideAssignment: (assignmentId: string) => void;
  openAssignments?: () => void;
}) {
  const groups = taskView?.today;
  const byAssignment = new Map(data.assignments.map((item) => [item.id, item]));
  const ordered = [
    ...new Set([
      ...(groups?.pastRecentIds ?? []),
      ...(groups?.pinnedIds ?? []),
      ...(groups?.dueTodayIds ?? []),
      ...(groups?.dueTomorrowIds ?? []),
      ...(groups?.dueThisWeekIds ?? []),
      ...(groups?.dueNextWeekIds ?? []),
      ...(groups?.laterIds ?? []),
      ...(groups?.undatedIds ?? []),
    ]),
  ].flatMap((id) => byAssignment.get(id) ?? []);
  const shown = ordered.slice(0, CARDS);
  const card = (assignment: Assignment) => {
    const course = data.courses.find((item) => item.id === assignment.courseId);
    const due = taskView?.deadlines?.[assignment.id];
    const state = taskView?.states?.[assignment.id];
    const { submitted, tone } = assignmentRowStatus(state, due);
    const selected = selection?.assignmentId === assignment.id;
    return (
      <ContextMenu
        key={assignment.id}
        actions={[
          {
            label: t("common.hide"),
            icon: EyeOff,
            run: () => hideAssignment(assignment.id),
          },
        ]}
      >
        <UiButton
          className={cx("workCard", tone.trim(), selected && "selected")}
          style={{ "--course": course?.color } as CSSProperties}
          aria-current={selected ? "true" : undefined}
          onClick={() => openTask(assignment.id)}
        >
          <small className="workCourse">{course?.title ?? "LMS"}</small>
          <b>{assignment.title}</b>
          <span className="workFoot">
            {due && (
              <DueChip
                due={due}
                submitted={submitted}
                locale={data.settings.locale}
              />
            )}
            <small>{submissionLabel(assignment, t, state)}</small>
          </span>
        </UiButton>
      </ContextMenu>
    );
  };
  return (
    <section
      className="todaySection dueSection"
      data-today-section="assignments"
    >
      <header>
        <h2>{t("common.assignments")}</h2>
        <span>{ordered.length || t("today.allClear")}</span>
        {openAssignments && (
          <UiButton className="textButton" onClick={openAssignments}>
            {t("common.allAssignments")} ›
          </UiButton>
        )}
      </header>
      {tasksLoading ? (
        <Skeleton count={3} />
      ) : ordered.length === 0 ? (
        <EmptyState compact>{t("today.nothingDueThisWeek")}</EmptyState>
      ) : (
        <div className={cx("workCards", tasksReveal)}>
          {shown.map(card)}
          {ordered.length > CARDS && openAssignments && (
            <UiButton className="workCard more" onClick={openAssignments}>
              <b>+{ordered.length - CARDS}</b>
              <small>{t("common.allAssignments")} ›</small>
            </UiButton>
          )}
        </div>
      )}
    </section>
  );
}
