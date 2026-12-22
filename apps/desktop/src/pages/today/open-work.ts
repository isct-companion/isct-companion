import { openGroups } from "../../components/assignments/AssignmentGroupList";
import type { Workspace } from "../../lib/model";
import type { TaskView } from "../../platform/core-query";

/** What is still to hand in, as Core groups it for Today: overdue first, then
 * the nearest deadline. */
export function openWork(data: Workspace, tasks: TaskView | undefined) {
  const assignments = new Map(data.assignments.map((item) => [item.id, item]));
  const courses = new Map(data.courses.map((item) => [item.id, item]));
  return openGroups(tasks?.today).flatMap(({ ids }) =>
    ids.flatMap((id) => {
      const assignment = assignments.get(id);
      return assignment
        ? {
            assignment,
            course: courses.get(assignment.courseId),
            deadline: tasks?.deadlines?.[id],
            state: tasks?.states?.[id],
          }
        : [];
    }),
  );
}
