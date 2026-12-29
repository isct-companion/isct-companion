import type { ComponentProps, ReactNode } from 'react'
import { ChevronDown, ChevronRight } from 'lucide-react'
import { Badge, Collapse, Group, Text } from '@mantine/core'
// The list's rows are the ones Lectures draws.
import { CourseRow } from '@app/features/courses/CourseRow'
import { examConflictLabel } from '@app/features/exams/ExamCards'
import type { ExamView } from '@app/generated/persistence'
import { t } from '@app/i18n'
import { formatJst, monthDay } from '@app/lib/civil-date'
import { useSettings } from '@app/stores/settings'
import { SubjectPapers } from './SubjectPapers'
import type { PapersRowState } from './use-row-papers'

interface PapersRowProps extends Pick<
  ComponentProps<typeof CourseRow>,
  'title' | 'notes' | 'color' | 'selected' | 'onOpen'
> {
  row: PapersRowState
  toggle: (row: string) => void
  code?: string
  /** After the number of papers, which a narrow column must not cut. */
  detail?: string
  chip?: ReactNode
}

/** One row and the past papers that unfold under it. A press toggles them
 * unless `onOpen` does something else. */
export function PapersRow({
  row,
  toggle,
  code,
  detail,
  chip,
  onOpen,
  ...props
}: PapersRowProps) {
  const { id, papersKey, papers, count, open } = row
  const unfolds = papersKey !== undefined
  const Glyph = open ? ChevronDown : ChevronRight
  const papersMeta = count ? `${t('examShare.title')} ${count}` : undefined
  return (
    <div data-exam-row={id}>
      <CourseRow
        kind="exam"
        meta={[code, papersMeta, detail].filter(Boolean).join(' · ')}
        trailing={
          <Group gap="space3" wrap="nowrap" c="muted">
            {chip}
            {unfolds && <Glyph size={14} aria-hidden />}
          </Group>
        }
        expanded={unfolds ? open : undefined}
        onOpen={onOpen ?? (unfolds ? () => toggle(id) : undefined)}
        {...props}
      />
      <Collapse expanded={open} pl="space7">
        {unfolds && <SubjectPapers papersKey={papersKey} state={papers} />}
      </Collapse>
    </div>
  )
}

/** An exam's tag is filled, a quiz's outlined (slotledger
 * approach/chip-variants); a cancelled exam or a class is neither. */
const dateVariant = ({ kind, status }: ExamView) => {
  if (kind === 'class' || status === 'cancelled') return 'light'
  return kind === 'quiz' ? 'outline' : 'filled'
}
const linkNote = ({ origin, courseId }: ExamView) => {
  if (origin === 'session') return t('exam.markedOnTheCalendar')
  return courseId ? undefined : t('common.notLinked')
}

interface ExamRowProps extends Pick<PapersRowProps, 'row' | 'toggle' | 'selected'> {
  exam: ExamView
  open: () => void
}

export function ExamRow({ exam, open, ...props }: ExamRowProps) {
  const { locale } = useSettings()
  const { date, startTime, endTime } = exam
  const variant = dateVariant(exam)
  const weekday = formatJst(date, locale, { weekday: 'short' })
  const detail = [
    exam.kind === 'quiz' && t('common.quiz'),
    startTime && endTime && `${startTime}–${endTime}`,
  ].filter(Boolean)
  const notes = [
    linkNote(exam),
    exam.status === 'cancelled' && t('exam.status.cancelled'),
  ].filter(Boolean)
  return (
    <PapersRow
      {...props}
      title={exam.title || exam.code}
      code={exam.code}
      detail={detail.join(' · ')}
      color={exam.color}
      onOpen={open}
      chip={
        <Badge
          color={variant === 'light' ? 'muted' : 'course'}
          variant={variant}
          component="time"
          title={formatJst(date, locale, { date: true, weekday: 'short' })}
          data-exam-date
        >
          {monthDay(date)} {weekday}
        </Badge>
      }
      notes={
        <>
          {notes.length > 0 && (
            <Text inherit truncate>
              {notes.join(' · ')}
            </Text>
          )}
          {exam.conflict && (
            <Text inherit truncate c="warn" fw={700}>
              {examConflictLabel(exam)}
            </Text>
          )}
        </>
      }
    />
  )
}
