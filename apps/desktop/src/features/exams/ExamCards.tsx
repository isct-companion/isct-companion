import { Button, Card, Group, Stack, Text } from '@mantine/core'
import { useState, type CSSProperties } from 'react'
import { Modal } from '@app/components/ui'
import type { ExamView } from '@app/generated/persistence'
import { t, type MessageKey } from '@app/i18n'
import { shownDate } from '@app/lib/civil-date'
import { CourseMark } from '@app/features/courses/CourseRow'
import { ExamEditor } from './ExamEditor'

/** A class the exam timetable lists in the exam period is not an exam. */
const KIND_LABELS: Record<ExamView['kind'], MessageKey> = {
  class: 'exam.classInExamWeek',
  quiz: 'common.quiz',
  exam: 'common.exam',
}
export const examKindLabel = (exam: Pick<ExamView, 'kind'>) => t(KIND_LABELS[exam.kind])

/** Why an exam needs the user's eye: the timetable moved past their edit. */
export const examConflictLabel = (exam: Pick<ExamView, 'conflict'>) =>
  exam.conflict &&
  t(exam.conflict.removed ? 'exam.noLongerInThePublished' : 'common.timetableChanged')

/** "2026/12/08 · 10:45–12:25", or the date with "Time not announced". */
export const examWhen = (exam: Pick<ExamView, 'date' | 'startTime' | 'endTime'>) =>
  `${shownDate(exam.date)} · ${
    exam.startTime && exam.endTime
      ? `${exam.startTime}–${exam.endTime}`
      : t('exam.timeNotAnnounced')
  }`

interface ExamCardsProps {
  exams: ExamView[]
  /** The course the page around them already names; an exam called otherwise
   * says so. */
  courseTitle?: string
}

export function ExamCards({ exams, courseTitle }: ExamCardsProps) {
  // The key, not a copy: an editor left open shows the exam as it is now.
  const [editingKey, setEditingKey] = useState<string | null>(null)
  const editing = exams.find((exam) => exam.key === editingKey)
  const close = () => setEditingKey(null)
  return (
    <Stack gap="space5" miw={0}>
      {exams.map((exam) => (
        <ExamCard
          key={exam.key}
          exam={exam}
          courseTitle={courseTitle}
          edit={() => setEditingKey(exam.key)}
        />
      ))}
      <Modal opened={Boolean(editing)} onClose={close} title={t('exam.editExam')}>
        {editing && (
          <ExamEditor
            key={editing.key}
            exam={editing}
            onSaved={close}
            onRemoved={close}
          />
        )}
      </Modal>
    </Stack>
  )
}

interface ExamCardProps extends Pick<ExamCardsProps, 'courseTitle'> {
  exam: ExamView
  edit: () => void
}

function ExamCard({ exam, courseTitle, edit }: ExamCardProps) {
  const title = exam.title || exam.code
  const kind = [
    examKindLabel(exam),
    exam.status === 'cancelled' && t('exam.status.cancelled'),
  ]
  const facts = [
    courseTitle === undefined && exam.code,
    !exam.courseId && t('common.notLinked'),
    exam.edited && t('exam.edited'),
  ].filter(Boolean)
  return (
    <Card
      component="article"
      padding="space6"
      style={
        {
          '--course': exam.color,
          overflowWrap: 'anywhere',
          // A class session from the exam timetable, not an exam.
          borderStyle: exam.kind === 'class' ? 'dashed' : undefined,
        } as CSSProperties
      }
    >
      <Stack gap="space2">
        <Group gap="space4" wrap="nowrap">
          <CourseMark />
          <Text size="xs" c="muted" flex={1}>
            {kind.filter(Boolean).join(' · ')}
            {exam.conflict && (
              <Text component="span" inherit c="warn" fw={700}>
                {' · '}
                {examConflictLabel(exam)}
              </Text>
            )}
          </Text>
          <Button variant="subtle" onClick={edit}>
            {t('common.edit')}
          </Button>
        </Group>
        {title !== courseTitle && <Text fw={600}>{title}</Text>}
        {facts.length > 0 && (
          <Text size="xs" c="muted">
            {facts.join(' · ')}
          </Text>
        )}
        <Text component="time" size="sm" dateTime={exam.date}>
          {examWhen(exam)}
        </Text>
        {exam.roomLabel && (
          <Text size="xs" c="muted">
            {exam.roomLabel}
          </Text>
        )}
        {exam.notes && (
          <Text size="xs" c="muted">
            {exam.notes}
          </Text>
        )}
      </Stack>
    </Card>
  )
}
