import { CircleCheck, Eye, EyeOff, Pin } from 'lucide-react'
import type { MenuAction } from '@app/components/ui'
import type { AssignmentState } from '@app/generated/persistence'
import { t, type MessageKey } from '@app/i18n'
import { assignmentRowStatus } from '@app/lib/academic'
import type { Assignment } from '@app/lib/model'
import { assignmentActions, type AssignmentMark } from '@app/stores/assignment-actions'
import { attemptUndoable } from '@app/stores/notifications'

/** What the notice says once a mark is on or off. */
const said: Record<AssignmentMark, readonly [on: MessageKey, off: MessageKey]> = {
  hidden: ['app.hidTitle', 'app.shownTitle'],
  pinned: ['app.pinnedTitle', 'app.unpinnedTitle'],
  done: ['app.markedDoneTitle', 'app.markedNotDoneTitle'],
}

/** Hides, pins or marks done an assignment on the person's own lists, with
 * an undo. */
export const markAssignment = (
  { id, title }: Pick<Assignment, 'id' | 'title'>,
  mark: AssignmentMark,
  on: boolean
) =>
  attemptUndoable(
    assignmentActions.mark(id, mark, on),
    t(said[mark][on ? 0 : 1], { title }),
    () => assignmentActions.mark(id, mark, !on)
  )

/** The right-click menu of an assignment's row, as on the phones. */
export const assignmentMenu = (
  assignment: Assignment,
  state: AssignmentState | undefined
): MenuAction[] => {
  const { finished, doneOffered } = assignmentRowStatus(state)
  const { hidden = false, pinned = false } = assignment
  const done = state === 'done'
  const action = (
    mark: AssignmentMark,
    on: boolean,
    label: MessageKey,
    icon: MenuAction['icon']
  ): MenuAction => ({
    label: t(label),
    icon,
    run: () => markAssignment(assignment, mark, on),
  })
  if (hidden) return [action('hidden', false, 'common.restore', Eye)]
  return [
    doneOffered &&
      action('done', !done, done ? 'common.markNotDone' : 'common.markDone', CircleCheck),
    (pinned || !finished) &&
      action('pinned', !pinned, pinned ? 'common.unpin' : 'common.pin', Pin),
    action('hidden', true, 'common.hide', EyeOff),
  ].filter((entry) => !!entry)
}
