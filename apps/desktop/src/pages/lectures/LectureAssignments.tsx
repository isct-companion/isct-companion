import { Button } from "@mantine/core";
import { DueChip } from "../../features/assignments/DueChip";
import type { Assignment, TermId, Workspace } from "../../lib/model";
import {
  assignmentMenu,
  markAssignment,
} from "../../features/assignments/marks";
import { assignmentRowStatus, submissionLabel } from "../../lib/academic";
import { AssignmentGroupList } from "../../features/assignments/AssignmentGroupList";
import { t } from "../../i18n";
import type { CourseEntry } from "../../features/lms";
import { type TaskView } from "../../api/core-query";
import type { LectureSearch } from "../../generated/persistence";
import { CourseRow } from "../../features/courses/CourseRow";

export function LectureAssignments({
  data,
  taskView,
  shownTerm,
  search,
  needle,
  entry,
  choose,
}: {
  data: Workspace;
  taskView?: TaskView;
  shownTerm?: TermId;
  search?: LectureSearch;
  needle: string;
  entry: CourseEntry | null;
  choose: (courseId: string, assignmentId?: string) => void;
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
    const { finished, tone } = assignmentRowStatus(state, due);
    return (
      <CourseRow
        key={assignment.id}
        kind="assignment"
        title={assignment.title}
        meta={`${course?.title ?? "LMS"} · ${submissionLabel(assignment, t, state)}`}
        color={course?.color}
        tone={tone}
        selected={entry?.assignmentId === assignment.id}
        actions={assignmentMenu(assignment, state)}
        trailing={
          due && (
            <DueChip
              due={due}
              finished={
                finished
                  ? t(state === "done" ? "common.done" : "common.submitted")
                  : undefined
              }
            />
          )
        }
        onOpen={() => choose(assignment.courseId, assignment.id)}
      />
    );
  };
  const hiddenRow = (assignment: Assignment) => {
    const course = courseById.get(assignment.courseId);
    return (
      <CourseRow
        key={assignment.id}
        kind="hidden"
        title={assignment.title}
        meta={course?.title ?? "LMS"}
        color={course?.color}
        trailing={
          <Button
            variant="subtle"
            onClick={() => markAssignment(assignment, "hidden", false)}
          >
            {t("common.restore")}
          </Button>
        }
      />
    );
  };
  return (
    <AssignmentGroupList
      key={shownTerm}
      groups={groups}
      assignments={byAssignment}
      row={workRow}
      hiddenRow={hiddenRow}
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
