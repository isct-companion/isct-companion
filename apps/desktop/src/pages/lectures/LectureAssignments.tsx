import { Button, UnstyledButton } from "@mantine/core";
import { DueChip } from "../../features/assignments/DueChip";
import type { Assignment, TermId, Workspace } from "../../lib/model";
import { assignmentRowStatus, submissionLabel } from "../../lib/academic";
import { AssignmentGroupList } from "../../features/assignments/AssignmentGroupList";
import { t } from "../../i18n";
import type { CourseEntry } from "../../features/lms";
import { type TaskView } from "../../api/core-query";
import type { LectureSearch } from "../../generated/persistence";
import styles from "../../features/courses/course-rows.module.scss";
import clsx from "clsx";

export function LectureAssignments({
  data,
  taskView,
  shownTerm,
  search,
  needle,
  entry,
  choose,
  restoreAssignment,
}: {
  data: Workspace;
  taskView?: TaskView;
  shownTerm?: TermId;
  search?: LectureSearch;
  needle: string;
  entry: CourseEntry | null;
  choose: (courseId: string, assignmentId?: string) => void;
  restoreAssignment?: (assignmentId: string) => void;
}) {
  const groups = shownTerm ? taskView?.byTerm[shownTerm] : taskView?.record;
  const byAssignment = new Map(data.assignments.map((item) => [item.id, item]));
  const courseById = new Map(data.courses.map((course) => [course.id, course]));
  const matchesWork = (assignment: Assignment) => {
    return Boolean(search?.assignmentIds.includes(assignment.id));
  };
  const workRow = (assignment: Assignment) => {
    const course = courseById.get(assignment.courseId);
    const due = taskView?.deadlines?.[assignment.id];
    const state = taskView?.states?.[assignment.id];
    const { submitted, tone } = assignmentRowStatus(state, due);
    return (
      <UnstyledButton
        key={assignment.id}
        className={clsx(
          styles.lectureRow,
          styles[tone],
          entry?.assignmentId === assignment.id && styles.selected,
        )}
        aria-current={
          entry?.assignmentId === assignment.id ? "true" : undefined
        }
        style={{ "--course": course?.color } as React.CSSProperties}
        onClick={() => choose(assignment.courseId, assignment.id)}
      >
        <b>{assignment.title}</b>
        <small>
          {course?.title ?? "LMS"} · {submissionLabel(assignment, t, state)}
        </small>
        {due && (
          <DueChip
            due={due}
            submitted={submitted}
            locale={data.settings.locale}
          />
        )}
      </UnstyledButton>
    );
  };
  const hiddenRow = (assignment: Assignment) => {
    const course = courseById.get(assignment.courseId);
    return (
      <div
        key={assignment.id}
        className={clsx(styles.lectureRow, styles.hidden)}
        style={{ "--course": course?.color } as React.CSSProperties}
      >
        <b>{assignment.title}</b>
        <small>{course?.title ?? "LMS"}</small>
        <Button
          variant="subtle"
          className={styles.lectureUnhide}
          onClick={() => restoreAssignment?.(assignment.id)}
        >
          {t("common.restore")}
        </Button>
      </div>
    );
  };
  return (
    <AssignmentGroupList
      key={shownTerm}
      groups={groups}
      assignments={byAssignment}
      row={workRow}
      hiddenRow={restoreAssignment ? hiddenRow : undefined}
      matches={needle ? matchesWork : undefined}
      pastLabel={t("lectures.pastDeadline")}
      empty={t(
        needle
          ? "lectures.noMatchingAssignments"
          : shownTerm
            ? "lectures.noAssignmentsThisQuarter"
            : "lectures.noAssignments",
      )}
    />
  );
}
