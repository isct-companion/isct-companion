import { MapPin, TriangleAlert } from 'lucide-react'
import type { Block, BlockAction } from '@app/features/timetable/block'
import type { SessionMark } from '@app/generated/persistence'
import { t, type MessageKey } from '@app/i18n'
import { attemptUndoable } from '@app/stores/notifications'
import { sessionActions } from '@app/stores/session-actions'
import { sessionReview } from '@app/stores/session-review'

/** What the Undo toast says after a session's mark changed. */
const MARKED: Record<SessionMark, MessageKey> = {
  exam: 'app.markedExam',
  quiz: 'app.markedQuiz',
  cancelled: 'app.markedCancelled',
  class: 'app.markedClass',
}

const MARKS: readonly { mark: SessionMark; label: MessageKey }[] = [
  { mark: 'exam', label: 'common.markAsExam' },
  { mark: 'quiz', label: 'common.markAsQuiz' },
  { mark: 'cancelled', label: 'common.markAsCancelled' },
]

const markSession = (key: string, mark: SessionMark) =>
  attemptUndoable(sessionActions.mark(key, mark), t(MARKED[mark]), () =>
    sessionActions.undoMark(key)
  )

/** The right-click menu of a class or exam Core gives a mark. The marks are
 * exclusive: choosing the current one makes the session a plain class again,
 * and Core keeps no mark when its sources already say so. A change to it that
 * waits for the person comes first. */
export const sessionMenu = (block: Block, changeRoom: () => void): BlockAction[] => {
  const waiting = block.review
  const reviews: BlockAction[] = waiting
    ? [
        {
          label: t('sessionReview.open'),
          icon: TriangleAlert,
          run: () => sessionReview.open(waiting),
        },
      ]
    : []
  if (!block.mark) return reviews
  const marks = MARKS.map(({ mark, label }): BlockAction => {
    const current = block.mark === mark
    return {
      label: t(label),
      current,
      section: t('timetable.thisLesson'),
      run: () => markSession(block.key, current ? 'class' : mark),
    }
  })
  if (!block.roomEditable) return [...reviews, ...marks]
  return [
    ...reviews,
    ...marks,
    { label: t('timetable.changeRoom'), icon: MapPin, run: changeRoom },
  ]
}
