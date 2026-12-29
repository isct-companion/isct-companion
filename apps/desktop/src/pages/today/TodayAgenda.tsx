import { CalendarCheck, ChevronRight } from 'lucide-react'
import type { CSSProperties } from 'react'
import { Badge, EmptyState, Stack, Text, UnstyledButton } from '@mantine/core'
import clsx from 'clsx'
import { useOpenPage } from '@app/features/navigation'
import { zoomFrom } from '@app/features/timetable/course-zoom'
import { t, type MessageKey } from '@app/i18n'
import { periodsLabel } from '@app/lib/periods'
import { Skeleton } from '@app/components/ui'
import { addCivilDays, formatJst } from '@app/lib/civil-date'
import { CourseMark } from '@app/features/courses/CourseRow'
import courseHueStyles from '@app/features/courses/course-hue.module.scss'
import type { AgendaRow, AgendaStatus, Occurrence } from '@app/generated/persistence'
import { useSettings, type Settings } from '@app/stores/settings'
import { useOpenItem } from './use-open-item'
import styles from './today.module.scss'

const STATUS_TEXT: Record<AgendaStatus, MessageKey> = {
  earlier: 'common.earlier',
  now: 'common.now',
  next: 'today.next',
  later: 'common.later',
}

/** The day of a class that is not today's. */
const dayLabel = (date: string, today: string, locale: Settings['locale']) => {
  if (date === today) return undefined
  if (date === addCivilDays(today, 1)) return t('common.tomorrow')
  return formatJst(date, locale, { date: true, weekday: 'short' })
}

interface TodayAgendaProps {
  rows?: AgendaRow[]
  nextClass?: Occurrence | null
  today: string
  loading: boolean
}

/** The class on now, or next, as one tinted card over the work. */
export function TodayAgenda({ rows, nextClass, today, loading }: TodayAgendaProps) {
  const { locale } = useSettings()
  const current = rows?.find((item) => item.highlighted)
  const lead = current?.occurrence ?? nextClass
  return (
    <section data-today-section="classes" aria-label={t('today.nextClass')}>
      {loading && <Skeleton count={1} />}
      {!loading && lead && (
        <ClassCard
          block={lead}
          state={t(STATUS_TEXT[current?.status ?? 'next'])}
          day={dayLabel(lead.date, today, locale)}
        />
      )}
      {!loading && !lead && (
        <EmptyState
          size="sm"
          icon={<CalendarCheck />}
          description={t('widget.noClasses')}
        />
      )}
    </section>
  )
}

interface ClassCardProps {
  block: Occurrence
  state: string
  day?: string
}

function ClassCard({ block, state, day }: ClassCardProps) {
  const { openLecture, openExam } = useOpenPage()
  const { openEvent } = useOpenItem()
  const exam = block.kind === 'exam'
  // The time column holds only the start time (and the day, unless it is
  // today), so an exam's kind and slot go in the detail line under the title.
  const detail = [
    block.roomLabel || block.subtitle,
    exam && periodsLabel(block.periods),
    block.conflictWith?.length &&
      t('today.overlapsCourses', { courses: block.conflictWith.join(', ') }),
  ]
    .filter(Boolean)
    .join(' · ')

  const open = (card: HTMLButtonElement) => {
    if (block.kind === 'event') return openEvent(block.id)
    if (exam && block.termId) return openExam(block.key, block.termId)
    // An exam without its term opens its course, never a lecture under the
    // exam's own id.
    const courseId = exam ? block.courseId : block.id
    if (!courseId) return
    if (!exam) zoomFrom(card)
    const { date, startTime, endTime } = block
    openLecture(courseId, { date, startTime, endTime })
  }

  return (
    <UnstyledButton
      className={clsx(styles.dayAgendaRow, courseHueStyles.courseHue)}
      style={{ '--course': block.color } as CSSProperties}
      onClick={(event) => open(event.currentTarget)}
    >
      <span className={styles.agendaState}>{state}</span>
      <time>
        {day && <small>{day}</small>}
        {block.startTime.replace(/^0/, '')}
      </time>
      <CourseMark />
      <Stack component="span" gap="space2" miw={0}>
        <Text component="b" fw={700} lh="normal" truncate>
          {block.title}
        </Text>
        <Text
          component="small"
          size="xs"
          lh="normal"
          c={block.conflict ? 'danger' : 'muted'}
          truncate
        >
          {exam && (
            <Badge
              className={styles.agendaTag}
              color="course"
              variant={block.quiz ? 'outline' : 'filled'}
            >
              {t(block.quiz ? 'common.quiz' : 'common.exam')}
            </Badge>
          )}
          {detail || (exam ? '' : '—')}
        </Text>
      </Stack>
      <ChevronRight size={16} aria-hidden />
    </UnstyledButton>
  )
}
