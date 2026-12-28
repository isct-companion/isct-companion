import type {
  AssignmentGroups,
  AssignmentState,
  CreditSplit,
  TaskDeadlineView,
} from "../generated/persistence";
import type { Assignment } from "./model";
import type { MessageKey } from "../i18n";
export { JST } from "./civil-date";

/** Credits in words, "2 credits (lecture 2)", instead of the syllabus code
 * "2-0-0 (2)" that reads as nothing to someone who never learned it. */
export function creditText(
  split: CreditSplit,
  translate: (key: MessageKey, values?: Record<string, unknown>) => string,
  total = split.lecture + split.exercise + split.lab,
): string {
  const parts = (["lecture", "exercise", "lab"] as const)
    .filter((kind) => split[kind] > 0)
    .map((kind) =>
      translate(`courses.creditKind.${kind}`, { count: split[kind] }),
    );
  const sum = translate("courses.creditTotal", { count: total });
  return parts.length > 0
    ? translate("courses.creditBreakdown", {
        total: sum,
        parts: parts.join(" · "),
      })
    : sum;
}

/** Render the state Core selected and the grade displayed by the LMS. */
export function submissionLabel(
  assignment: Assignment,
  translate: (key: MessageKey) => string,
  state: AssignmentState | undefined,
): string {
  if (state === "graded")
    return assignment.grade
      ? `${translate("status.graded")} ${assignment.grade}`
      : translate("status.graded");
  if (state === "submitted") return translate("status.submitted");
  return translate(
    assignment.submission === "open" ? "status.open" : "status.unknown",
  );
}

/** Core's groups in one list: what was missed, what is pinned, then the
 * nearest deadline first and what has none. */
export function attentionOrder(groups: AssignmentGroups | undefined): string[] {
  return [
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
  ];
}

/** Visual status of a list row and its deadline chip. */
export function assignmentRowStatus(
  state: AssignmentState | undefined,
  deadline: TaskDeadlineView | undefined,
) {
  const submitted = state === "submitted" || state === "graded";
  const tone =
    deadline?.state === "overdue"
      ? submitted
        ? "closed"
        : "missed"
      : submitted
        ? "done"
        : undefined;
  return { submitted, tone } as const;
}
