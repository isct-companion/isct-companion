import type { CourseContent } from '@app/generated/persistence'
import { t } from '@app/i18n'
import { formatJst } from '@app/lib/civil-date'
import { lessonActions } from '@app/stores/lesson-actions'
import { attemptUndoable } from '@app/stores/notifications'

/** A lesson's rail label and, when that is a bare number, the number. */
interface Named {
  label: string | null
  labelNumber: number | null
}
export type Lesson = Named & { id: number }

/** A rail label as the desktop words it: Core's lesson number in the UI
 * language, another series (演習 3) as Core labels it. */
export const lessonName = ({ label, labelNumber }: Named) =>
  labelNumber != null ? t('lms.lessonNumber', { number: labelNumber }) : (label ?? '')

/** A class's day as the lists and messages name it: 2026/10/05 (Mon). */
export const classDay = (occurrence: string, locale: string) =>
  formatJst(occurrence, locale, { date: true, weekday: 'short' })

/** A date (`YYYY-MM-DD`) as a class day. */
export const dateDay = (date: string, locale: string) =>
  classDay(`${date}T00:00:00+09:00`, locale)

const recordedText = (
  { classAt, classAtToday }: CourseContent,
  occurrence: string,
  lesson: string,
  locale: string
) => {
  if (occurrence !== classAt)
    return t('lessonDates.classSetTo', { date: classDay(occurrence, locale), lesson })
  // `classAt` is today's class, or the next one.
  if (classAtToday)
    return t('app.todaysTimeClassIsRecorded', {
      time: formatJst(occurrence, locale, { time: true }),
      lesson,
    })
  return t('app.yourNextClassDateIs', {
    date: formatJst(occurrence, locale, { date: true, weekday: 'short', time: true }),
    lesson,
  })
}

/** Sets which lesson a class was; Undo puts back the marks Core read before. */
export const recordLesson = (
  content: CourseContent,
  occurrence: string,
  lesson: Lesson,
  locale: string
) => {
  const { courseId, marks } = content
  attemptUndoable(
    lessonActions.record(courseId, occurrence, lesson.id),
    recordedText(content, occurrence, lessonName(lesson), locale),
    () => lessonActions.restoreMarks(courseId, marks)
  )
}
