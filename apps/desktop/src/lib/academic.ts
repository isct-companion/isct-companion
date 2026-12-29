import type {
  AssignmentState,
  CreditSplit,
  TaskDeadlineView,
} from '@app/generated/persistence'
import type { MessageKey } from '@app/i18n'
import type { Assignment } from './model'
export { JST } from './civil-date'

/** Credits in words, "2 credits (lecture 2)", instead of the syllabus code
 * "2-0-0 (2)" that reads as nothing to someone who never learned it. */
export const creditText = (
  split: CreditSplit,
  translate: (key: MessageKey, values?: Record<string, unknown>) => string,
  total = split.lecture + split.exercise + split.lab
): string => {
  const parts = (['lecture', 'exercise', 'lab'] as const)
    .filter((kind) => split[kind] > 0)
    .map((kind) => translate(`courses.creditKind.${kind}`, { count: split[kind] }))
  const sum = translate('courses.creditTotal', { count: total })
  return parts.length > 0
    ? translate('courses.creditBreakdown', {
        total: sum,
        parts: parts.join(' · '),
      })
    : sum
}

/** Render the state Core selected and the grade displayed by the LMS. */
export const submissionLabel = (
  assignment: Assignment,
  translate: (key: MessageKey) => string,
  state: AssignmentState | undefined
): string => {
  if (state === 'graded')
    return assignment.grade
      ? `${translate('status.graded')} ${assignment.grade}`
      : translate('status.graded')
  if (state === 'submitted') return translate('status.submitted')
  if (state === 'done') return translate('common.done')
  return translate(assignment.submission === 'open' ? 'status.open' : 'status.unknown')
}

const rowTone = (finished: boolean, overdue: boolean) => {
  if (overdue) return finished ? 'closed' : 'missed'
  return finished ? 'done' : undefined
}

/** Visual status of a list row and its deadline chip. */
export const assignmentRowStatus = (
  state: AssignmentState | undefined,
  deadline?: TaskDeadlineView | null
) => {
  const onLms = state === 'submitted' || state === 'graded'
  const finished = onLms || state === 'done'
  const tone = rowTone(finished, deadline?.state === 'overdue')
  return { finished, doneOffered: !onLms, tone } as const
}
