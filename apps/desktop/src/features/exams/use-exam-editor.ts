import { useEffect, useRef, useState } from 'react'
import { isNotEmpty, useForm } from '@mantine/form'
import { useScheduleQuery } from '@app/api/core-query'
import type { ExamSchedule, ExamView } from '@app/generated/persistence'
import { useFormGuard } from '@app/hooks/use-submission-guard'
import { t } from '@app/i18n'
import { examActions } from '@app/stores/exam-actions'
import { attempt, notify } from '@app/stores/notifications'

/** `courseId` is the course chosen but not saved yet; undefined keeps the
 * saved link. */
type ExamForm = {
  courseId?: string
  date: string
  startTime: string
  endTime: string
  room: string
}
const scheduleOf = ({ date, startTime, endTime, room }: ExamForm): ExamSchedule => ({
  date: date.trim(),
  startTime: startTime.trim(),
  endTime: endTime.trim(),
  room: room.trim(),
})

export interface ExamEditorProps {
  exam: ExamView
  onSaved?: () => void
  onRemoved?: () => void
}

/** An exam's form and what its buttons do. */
export function useExamEditor({ exam, onSaved, onRemoved }: ExamEditorProps) {
  const { date, room } = exam
  const startTime = exam.startTime ?? ''
  const endTime = exam.endTime ?? ''
  const element = useRef<HTMLFormElement>(null)
  /** A half-typed time reads as an empty one, which would clear the time. */
  const unfinished = (name: string) => {
    const field = element.current?.elements.namedItem(name)
    return (
      field instanceof HTMLInputElement && field.validity.badInput && t('forms.wholeTime')
    )
  }
  const form = useForm<ExamForm>({
    initialValues: { courseId: undefined, date, startTime, endTime, room },
    // Saving changes the exam, and so the values, before it may still fail.
    clearInputErrorOnChange: false,
    validate: {
      date: isNotEmpty(t('forms.required')),
      startTime: () => unfinished('startTime'),
      endTime: () => unfinished('endTime'),
    },
  })
  const submit = useFormGuard(form)
  const [saved, setSaved] = useState(false)
  // A session marked on the calendar is its own course's; it has no link.
  const published = exam.origin === 'published'
  const courseId = form.values.courseId ?? exam.courseId ?? ''
  const association = useScheduleQuery(
    { kind: 'examAssociation', examKey: exam.key, courseId: courseId || null },
    published
  )

  // The fields start again from an exam that changed.
  const { setValues } = form
  useEffect(
    () => setValues({ date, startTime, endTime, room }),
    [setValues, date, startTime, endTime, room]
  )

  const run = (action: () => Promise<unknown>, done?: () => void) => {
    setSaved(false)
    return submit(async () => {
      await action()
      setSaved(true)
      done?.()
    })
  }
  /** The one Save: the course link first, then the schedule fields. */
  const save = (values: ExamForm) =>
    run(async () => {
      const schedule = scheduleOf(values)
      const linkChanged = published && courseId !== (exam.courseId ?? '')
      if (!linkChanged) return examActions.edit(exam.key, schedule)
      await examActions.link(exam.key, courseId || undefined)
      form.setFieldValue('courseId', undefined)
      return examActions.edit(exam.key, schedule, true)
    }, onSaved)
  const reset = () => void run(() => examActions.resetToPublished(exam.key), onSaved)
  /** Settles a conflict on these values; Core records today's published facts
   * beside them. */
  const settle = (schedule: ExamSchedule) =>
    void run(() => examActions.edit(exam.key, schedule))
  const remove = () =>
    void run(
      () => examActions.remove(exam.key),
      () => {
        onRemoved?.()
        notify.undoable(t('exam.examDeleted'), () =>
          attempt(examActions.undoRemove(exam))
        )
      }
    )

  return {
    element,
    form,
    published,
    courseId,
    courses: association.value?.courses,
    /** Other exams the chosen course already has. */
    others: published && courseId ? (association.value?.conflicts ?? []) : [],
    error: form.errors.root || association.error,
    saved,
    /** The form differs from what "saved" was said of. */
    touched: () => setSaved(false),
    save,
    reset,
    settle,
    remove,
  }
}
