import { useState } from 'react'
import { scheduleQuery, useScheduleQuery } from '@app/api/core-query'
import type { ClassDayDraft, ClassDayEdit } from '@app/generated/persistence'
import { t } from '@app/i18n'
import { lessonActions } from '@app/stores/lesson-actions'
import { attempt, attemptUndoable } from '@app/stores/notifications'

const EMPTY_DRAFT: ClassDayDraft = { marks: [], add: [], remove: [] }

/** A draft of a course's class days. Core makes each change to it
 * (`ClassDayEdit`) and previews it; the editor keeps the drafts it gets back
 * for one step of Undo and Redo. */
export function useClassDays(courseId: string, now: string, opened: boolean) {
  const [draft, setDraft] = useState(EMPTY_DRAFT)
  const [before, setBefore] = useState<ClassDayDraft | null>(null)
  const [undone, setUndone] = useState<ClassDayDraft | null>(null)
  const view = useScheduleQuery({ kind: 'classDays', courseId, now, draft }, opened).value

  const change = async (edit: ClassDayEdit) => {
    const next = await scheduleQuery({ kind: 'classDays', courseId, now, draft, edit })
    if (!next) return
    setBefore(draft)
    setUndone(null)
    setDraft(next.draft)
  }
  const undo = () => {
    if (!before) return
    setUndone(draft)
    setDraft(before)
    setBefore(null)
  }
  const redo = () => {
    if (!undone) return
    setBefore(draft)
    setDraft(undone)
    setUndone(null)
  }
  const reset = () => {
    setDraft(EMPTY_DRAFT)
    setBefore(null)
    setUndone(null)
  }
  const save = () =>
    attemptUndoable(lessonActions.saveDays(courseId, draft), t('lessonDates.saved'), () =>
      lessonActions.undoDays(courseId)
    )
  return {
    view,
    change: (edit: ClassDayEdit) => attempt(change(edit)),
    undo,
    canUndo: before !== null,
    redo,
    canRedo: undone !== null,
    reset,
    save,
  }
}
