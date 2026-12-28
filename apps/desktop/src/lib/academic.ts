import type {
  AssignmentState,
  CreditSplit,
  TaskDeadlineView,
} from "../generated/persistence";
import type { Assignment } from "./model";
import type { MessageKey } from "../i18n";
export { JST } from "./civil-date";

/** A quarter as people read it: "2026-3Q" is "2026 3Q". */
export const termLabel = (term: string) => term.replace("-", " ");

/** The academic year of a quarter: 2026 for "2026-3Q". */
export const termYear = (term: string) => Number(term.slice(0, 4));

/** A quarter within its year: "3Q" for "2026-3Q". */
export const termQuarter = (term: string) => term.slice(5);

/** A state with the quarters it holds in: "Added · 2027 1Q / 2027 3Q". */
export const withTerms = (label: string, terms: readonly string[]) =>
  `${label} · ${terms.map(termLabel).join(" / ")}`;

/** A credit count: whole, or to one place where a course over several
 * quarters counts in halves or thirds of each. */
export const creditCount = (value: number) =>
  Number.isInteger(value) ? String(value) : value.toFixed(1);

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

/** Visual status of a list row and its deadline chip. */
export function assignmentRowStatus(
  state: AssignmentState | undefined,
  deadline: TaskDeadlineView | undefined,
) {
  const submitted = state === "submitted" || state === "graded";
  const tone =
    deadline?.state === "overdue"
      ? submitted
        ? " closed"
        : " missed"
      : submitted
        ? " done"
        : "";
  return { submitted, tone };
}
