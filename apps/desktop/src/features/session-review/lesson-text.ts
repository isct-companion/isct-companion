import type { ReviewLesson, SessionField, SessionMark } from '@app/generated/persistence'
import { t, type MessageKey } from '@app/i18n'
import { formatDay } from '@app/lib/civil-date'

const MARK_LABELS: Record<SessionMark, MessageKey> = {
  class: 'sessionReview.class',
  exam: 'common.exam',
  quiz: 'common.quiz',
  cancelled: 'common.noClass',
}

/** One side of a field that waits. */
export const fieldValue = (field: SessionField, value: string | null) => {
  if (!value) return t('courses.none')
  return field === 'mark' ? t(MARK_LABELS[value as SessionMark]) : value
}

/** "2026/12/08 (Tue) 10:45–12:25 · W9-324 · Exam". */
export const lessonText = (lesson: ReviewLesson, locale: string) =>
  [
    `${formatDay(lesson.date, locale, { weekday: 'short' })} ${lesson.startTime}–${lesson.endTime}`,
    lesson.room,
    lesson.mark !== 'class' && t(MARK_LABELS[lesson.mark]),
  ]
    .filter(Boolean)
    .join(' · ')
