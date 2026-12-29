import { Button, Group, Text } from '@mantine/core'
import { useLocalStorage } from '@mantine/hooks'
import type { CSSProperties } from 'react'
import { nativeOs } from '@app/api/desktop-bridge'
import { CourseMark } from '@app/features/courses/CourseRow'
import type { Block } from '@app/features/timetable/block'
import { WeekTimetable } from '@app/features/timetable/timetable'
import timetableStyles from '@app/features/timetable/timetable.module.scss'
import { planningColumns } from '@app/features/timetable/workspace'
import { useClock } from '@app/hooks/use-clock'
import { t } from '@app/i18n'
import { tokyoToday } from '@app/lib/clock'
import { DAYS } from '@app/lib/course-query'
import { primaryModifierName } from '@app/platform/shortcuts'
import { courseEditors } from '@app/stores/course-editors'
import { useSharedRecords } from '@app/stores/shared-records'
import { usePlanner } from './use-planner'
import styles from './courses.module.scss'

/** The finder's condition for a course with no weekly slot. */
const INTENSIVE = '集中'

/** The quarter's typical week. A free slot, or the lane of courses without
 * one, searches for courses at that time. */
export function QuarterTimetable() {
  const {
    term,
    overview,
    planning,
    finder,
    searching,
    panel,
    startSearch,
    openCourse,
    closePanel,
  } = usePlanner()
  const { events } = useSharedRecords()
  const now = useClock()
  const [weekLength, setWeekLength] = useLocalStorage<'5' | '7'>({
    key: 'isct-companion-courses-week-length',
    defaultValue: '5',
    getInitialValueInEffect: false,
  })

  const wholeWeek = weekLength === '7'
  // Only the quarter running now marks today's weekday, with the now line.
  const today = term === overview.currentTerm ? tokyoToday(now) : undefined
  const columns = planningColumns(planning, today)
  // Five days still show a weekend day the quarter meets on (Core's
  // `weekLength`).
  const shown = wholeWeek ? columns : columns.slice(0, planning?.weekLength ?? 5)
  const unscheduled = (planning?.courses ?? []).filter(({ meetings }) => !meetings.length)
  const intensiveSearched = searching && finder.keys.includes(INTENSIVE)

  const searchTime = (key: string, append: boolean, slot?: string) => {
    startSearch()
    finder.toggleTime(key, append, slot)
  }
  const pickSlot = (day: number, from: number, to: number, append: boolean) => {
    // With a course open on the right, an empty cell just closes it.
    if (panel?.kind === 'course') return closePanel()
    searchTime(`${DAYS[day - 1]}${from}-${to}`, append, `${day}:${from}-${to}`)
  }
  const openBlock = (block: Block) => {
    if (block.kind === 'course') return openCourse(block.id, 'list')
    const event = events.find(({ id }) => id === block.id)
    if (event) courseEditors.editEvent({ event, term: event.termId })
  }

  return (
    <section className={timetableStyles.ttCard}>
      <Group variant="bar" wrap="nowrap">
        <Button
          variant={intensiveSearched ? 'light' : 'default'}
          size="compact-xs"
          aria-pressed={intensiveSearched}
          title={`${t('courses.findIntensiveCourses')} · ${t('timetable.slotAppendHint', {
            modifier: primaryModifierName(nativeOs()),
          })}`}
          onClick={(event) => searchTime(INTENSIVE, event.metaKey || event.ctrlKey)}
        >
          {t('timetable.intensiveUnscheduled')}
        </Button>
        <Group gap="space3" wrap="nowrap" miw={0} className={styles.intensiveCourses}>
          {unscheduled.map((course) => (
            <Button
              size="compact-sm"
              variant="light"
              color="ink"
              leftSection={<CourseMark />}
              key={course.id}
              style={{ '--course': course.color } as CSSProperties}
              onClick={() => openCourse(course.id, 'list')}
            >
              {course.title}
            </Button>
          ))}
          {!unscheduled.length && (
            <Text size="xs" c="muted">
              {t('courses.none')}
            </Text>
          )}
        </Group>
        <Button
          variant="default"
          size="compact-xs"
          ms="auto"
          data-week-length
          aria-pressed={wholeWeek}
          title={t('courses.showTheWeekend')}
          onClick={() => setWeekLength(wholeWeek ? '5' : '7')}
        >
          {wholeWeek ? t('courses.sevenDays') : t('courses.fiveDays')}
        </Button>
      </Group>
      <WeekTimetable
        days={shown}
        axis={planning?.axis}
        onSelect={openBlock}
        now={now}
        onSlot={pickSlot}
        onAddEvent={(day, periods) =>
          courseEditors.editEvent({ term, slot: { day, periods } })
        }
        activeSlots={searching ? finder.slots : undefined}
      />
    </section>
  )
}
