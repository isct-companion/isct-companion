import { EyeOff } from "lucide-react";
import { openGroups } from "../../components/assignments/AssignmentGroupList";
import type { ContextAction } from "../../components/ui";
import { t } from "../../i18n";
import type { Workspace } from "../../lib/model";
import type { TaskView } from "../../platform/core-query";

/** What is still to hand in, as Core groups it for Today: overdue first, then
 * the nearest deadline. */
export function openWork(data: Workspace, tasks: TaskView | undefined) {
  const assignments = new Map(data.assignments.map((item) => [item.id, item]));
  const courses = new Map(data.courses.map((item) => [item.id, item]));
  return openGroups(tasks?.today).flatMap(({ name, ids }) =>
    ids.flatMap((id) => {
      const assignment = assignments.get(id);
      return assignment
        ? {
            assignment,
            course: courses.get(assignment.courseId),
            deadline: tasks?.deadlines?.[id],
            group: name,
          }
        : [];
    }),
  );
}

/** Absent when the workspace is read-only. */
export type HideAssignment = ((assignmentId: string) => void) | undefined;

/** The right-click menu of an assignment wherever Today draws one. */
export const workActions = (
  assignmentId: string,
  hide: HideAssignment,
): ContextAction[] =>
  hide
    ? [
        {
          label: t("common.hide"),
          icon: EyeOff,
          run: () => hide(assignmentId),
        },
      ]
    : [];
