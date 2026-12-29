import { useState, type CSSProperties } from 'react'
import { Stack, UnstyledButton } from '@mantine/core'
import clsx from 'clsx'
import { blockHalves, type Block } from '@app/features/timetable/block'
import { tokyoToday } from '@app/lib/clock'
import { TitleRow } from '@app/components/TitleRow'
import { ErrorBanner, Skeleton } from '@app/components/ui'
import { CLOCK, WeekTimetable, type DayColumn } from '@app/features/timetable/timetable'
import { agendaColumns } from '@app/features/timetable/workspace'
import { useOpenPage } from '@app/features/navigation'
import { useScheduleQuery } from '@app/api/core-query'
import { useClock } from '@app/hooks/use-clock'
import { addCivilDays, civilWeekday } from '@app/lib/civil-date'
import { withoutIdleEvening } from '@app/lib/timetable-layout'
import { useSharedRecords } from '@app/stores/shared-records'
import { t } from '@app/i18n'
import timetable from '@app/features/timetable/timetable.module.scss'
import { ClassRoomEditor } from './ClassRoomEditor'
import { dueByDay } from './due-by-day'
import { sessionMenu } from './session-menu'
import { TodayRecent } from './TodayRecent'
import { useOpenItem } from './use-open-item'
import { useTodayAgenda } from './use-today-agenda'
import { WeekPicker } from './WeekPicker'
import styles from './today.module.scss'

const mondayOf = (date: string) => addCivilDays(date, 1 - civilWeekday(date))

/** The week, with what is new under it; the two share the column's height.
 * Its dates are independent of the quarter used for course planning. */
export function CalendarView() {
  const records = useSharedRecords()
  const { openLecture, openExam } = useOpenPage()
  const { openAssignment, openEvent } = useOpenItem()
  // The today column and the now line come from one clock instant.
  const now = useClock()
  const today = tokyoToday(now)
  const [anchor, setAnchor] = useState<string>()
  // Which way the last step went: the grid slides in from that side.
  const [slide, setSlide] = useState(0)
  const [roomOf, setRoomOf] = useState<Block>()
  const date = anchor ?? today
  const from = mondayOf(date)
  const view = useScheduleQuery({ kind: 'timetableWeeks', monday: from, reach: 0 })
  const { agenda, latest } = useTodayAgenda()

  const week = view.value?.[0]
  const columns = agendaColumns(week?.agendas ?? [], today)
  const ends = columns
    .flatMap((column) => column.blocks)
    .map((block) => block.grid?.endTime ?? block.endTime)
    .filter((end) => CLOCK.test(end))
  const axis = week && withoutIdleEvening(week.axis, ends)
  // The class on now, or next, as Core's Today names it.
  const lead =
    agenda?.rows.find((row) => row.highlighted)?.occurrence ?? agenda?.nextClass
  const leadKeys = new Set(
    lead ? blockHalves(lead as Block).map(({ block }) => block.key) : []
  )
  const due = dueByDay(latest?.tasks, records)
  const dueOn = (column: DayColumn) => (column.date && due.get(column.date)) || []
  const dueRows = Math.max(0, ...columns.map((column) => dueOn(column).length))

  const go = (next?: string) => {
    setSlide(Math.sign((next ?? today).localeCompare(date)))
    setAnchor(next)
  }
  const openBlock = (block: Block) => {
    if (block.kind === 'event') return openEvent(block.id)
    if (block.kind === 'exam') {
      if (block.termId) openExam(block.key, block.termId)
      return
    }
    openLecture(block.id, {
      term: block.termId,
      date: block.date,
      startTime: block.startTime,
      endTime: block.endTime,
    })
  }
  const actionsFor = (block: Block) =>
    block.kind === 'event'
      ? [{ label: t('common.edit'), run: () => openBlock(block) }]
      : sessionMenu(block, () => setRoomOf(block))

  // Under each day, where a deadline late in the evening is looked for.
  const dueCell = (column: DayColumn) =>
    dueOn(column).map((item) => (
      <UnstyledButton
        key={item.id}
        className={clsx(styles.ttDueItem, item.late && styles.late)}
        style={{ '--course': item.color } as CSSProperties}
        title={`${item.time} ${item.title}`}
        onClick={() => openAssignment(item.id)}
      >
        <time>{item.time}</time>
        <span>{item.title}</span>
      </UnstyledButton>
    ))

  return (
    <Stack
      component="section"
      variant="column"
      gap={0}
      className={styles.calendarWorkspace}
      aria-label={t('today.calendar')}
      style={
        {
          '--axis-rows': axis?.length ?? 0,
          '--due-rows': dueRows,
        } as CSSProperties
      }
    >
      <TitleRow>
        <WeekPicker
          date={date}
          today={today}
          from={week?.monday ?? from}
          to={week?.agendas.at(-1)?.date ?? addCivilDays(from, 6)}
          isThisWeek={from === mondayOf(today)}
          go={go}
        />
      </TitleRow>
      <div className={clsx(timetable.ttCard, styles.ttCard)}>
        {!view.value && view.pending && <Skeleton shape="week" />}
        {!view.value && !view.pending && view.error && (
          <ErrorBanner onRetry={view.retry} title={view.error}>
            {t('today.scheduleLoadFailed')}
          </ErrorBanner>
        )}
        {view.value && (
          <Stack
            key={from}
            variant="column"
            gap={0}
            className={slide ? styles.weekSlide : undefined}
            style={{ '--slide': slide } as CSSProperties}
          >
            <WeekTimetable
              days={columns}
              axis={axis}
              compact
              foot={dueRows > 0 ? { label: t('lms.due'), cell: dueCell } : undefined}
              onSelect={openBlock}
              leadKeys={leadKeys}
              actionsFor={actionsFor}
              now={now}
              zoom
            />
          </Stack>
        )}
      </div>
      <TodayRecent items={agenda ? [...agenda.recent, ...agenda.moreRecent] : []} />
      {roomOf && (
        <ClassRoomEditor
          key={roomOf.key}
          block={roomOf}
          close={() => setRoomOf(undefined)}
        />
      )}
    </Stack>
  )
}
