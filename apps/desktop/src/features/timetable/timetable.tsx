import clsx from 'clsx'
import type { CSSProperties, ReactNode } from 'react'
import { Box, Group, Stack, Text, UnstyledButton } from '@mantine/core'
import { primaryModifierName } from '@app/platform/shortcuts'
import { nativeOs } from '@app/api/desktop-bridge'
import { t, type MessageKey } from '@app/i18n'
import { ContextMenu } from '@app/components/ui'
import { axisRows, nowPercent } from '@app/lib/timetable-layout'
import { jstMinutes } from '@app/lib/civil-date'
import type { TimetableAxis } from '@app/generated/persistence'
import { blockHalves, type Block, type BlockAction, type BlockHalf } from './block'
import { TimetableBlock } from './TimetableBlock'
import styles from './timetable.module.scss'

export const dayNames: MessageKey[] = [
  'common.weekdayLong.monday',
  'common.weekdayLong.tuesday',
  'common.weekdayLong.wednesday',
  'common.weekdayLong.thursday',
  'common.weekdayLong.friday',
  'common.weekdayLong.saturday',
  'common.weekdayLong.sunday',
]

/** The three-letter names, in the order of `dayNames`. */
export const dayShort: MessageKey[] = [
  'common.weekday.mon',
  'common.weekday.tue',
  'common.weekday.wed',
  'common.weekday.thu',
  'common.weekday.fri',
  'common.weekday.sat',
  'common.weekday.sun',
]

/** A time the grid can place; a block without one is not drawn. */
export const CLOCK = /^\d{1,2}:\d{2}$/
// Classes run Monday to Saturday; Sunday has no teaching slots to pick.
const SLOT_DAYS = 6

export interface DayColumn {
  label: MessageKey
  date?: string
  isToday?: boolean
  calendarNotice?: string
  noClasses?: boolean
  blocks: Block[]
}

type AxisRow = ReturnType<typeof axisRows>[number]

/** The part of the day a row of the axis takes. */
const rowSpan = (row: AxisRow) => ({
  top: `${row.topPercent}%`,
  height: `${row.heightPercent}%`,
})

const hasTimes = ({ block }: BlockHalf) =>
  CLOCK.test(block.startTime) && CLOCK.test(block.endTime)

interface WeekTimetableProps {
  days: DayColumn[]
  axis?: TimetableAxis
  onSelect?: (block: Block) => void
  /** The class on now, or next, by its blocks' keys: drawn outlined in its
   * course's colour so the eye finds it in the week. */
  leadKeys?: ReadonlySet<string>
  /** A row under the last period, with its name beside it and each day's
   * part (Today: the work due). */
  foot?: { label: string; cell: (column: DayColumn) => ReactNode }
  /** Blocks keep to a line of title and the room: a person who knows the
   * week reads a class by its colour and first characters. */
  compact?: boolean
  /** The shell clock (`useClock`); draws the now line in the column marked
   * today, which the caller derives from the same instant. */
  now?: string
  /** Clicking the free area of a teaching slot (day is 1 = Monday); `append` with ⌘/Ctrl. */
  onSlot?: (day: number, from: number, to: number, append: boolean) => void
  /** Right-clicking a teaching slot offers a weekly event there. */
  onAddEvent?: (day: number, periods: [number, number]) => void
  /** Slots to highlight, as `${day}:${from}-${to}`. */
  activeSlots?: ReadonlySet<string>
  /** Right-click entries for a block; none leaves the native menu alone. */
  actionsFor?: (block: Block) => BlockAction[]
  /** A click on a class opens its course page, so the block morphs into
   * that page's title (`course-zoom`). */
  zoom?: boolean
}

export function WeekTimetable({
  days,
  axis,
  onSelect,
  leadKeys,
  foot,
  compact,
  now,
  onSlot,
  onAddEvent,
  activeSlots,
  actionsFor,
  zoom,
}: WeekTimetableProps) {
  const rows = axis ? axisRows(axis) : []
  const slots = rows.flatMap(({ periods, ...row }) =>
    periods ? [{ ...row, periods }] : []
  )
  const nowOffset = now && axis ? nowPercent(axis, jstMinutes(new Date(now))) : undefined
  const noticed = days.some((column) => column.calendarNotice)
  // A block without readable times is left out rather than breaking the page.
  const columns = days.map((column, index) => ({
    column,
    day: index + 1,
    blocks: column.blocks.flatMap(blockHalves).filter(hasTimes),
  }))
  // The right-click marks are invisible until someone is told: the tip
  // points at the first class drawn that has them.
  const tipKey =
    actionsFor &&
    columns
      .flatMap(({ blocks }) => blocks)
      .find(({ block }) => actionsFor(block).length > 0)?.block.key

  return (
    <Stack
      variant="column"
      gap={0}
      className={clsx(styles.tt, noticed && styles.hasCalendarNotice)}
      data-compact={compact || undefined}
      style={{ '--days': days.length } as CSSProperties}
    >
      <div
        className={styles.ttGrid}
        role="grid"
        aria-label={t('timetable.weeklyTimetable')}
      >
        <div className={styles.ttCorner} />
        {days.map((column) => (
          <DayHead key={column.label} column={column} noticed={noticed} />
        ))}
        <div className={styles.ttAxis}>
          {rows.map((row) => (
            <div
              className={clsx(row.isBreak && styles.lunch)}
              key={row.label}
              style={rowSpan(row)}
            >
              <b>{row.isBreak ? t('timetable.breakBand') : row.label}</b>
              {/* Start over end, like a printed timetable: the column is
                  too narrow for one "08:50–10:30" line. */}
              <small>{row.start}</small>
              <small>{row.end}</small>
            </div>
          ))}
        </div>
        {columns.map(({ column, day, blocks }) => (
          <div
            className={clsx(styles.ttCol, column.noClasses && styles.noClasses)}
            key={column.label}
          >
            {onSlot &&
              day <= SLOT_DAYS &&
              slots.map((row) => {
                const [from, to] = row.periods
                return (
                  <TeachingSlot
                    key={row.label}
                    label={`${t(column.label)} ${row.label}`}
                    span={rowSpan(row)}
                    active={Boolean(activeSlots?.has(`${day}:${from}-${to}`))}
                    pick={(append) => onSlot(day, from, to, append)}
                    addEvent={onAddEvent && (() => onAddEvent(day, [from, to]))}
                  />
                )
              })}
            {rows.map((row) => (
              <i
                className={row.isBreak ? styles.ttLunch : styles.ttRule}
                key={row.label}
                style={row.isBreak ? rowSpan(row) : { top: rowSpan(row).top }}
              />
            ))}
            {axis &&
              blocks.map(({ block, side }) => (
                <TimetableBlock
                  key={block.key}
                  block={block}
                  side={side}
                  axis={axis}
                  lead={leadKeys?.has(block.key)}
                  zoom={zoom}
                  actions={actionsFor?.(block)}
                  tip={block.key === tipKey}
                  onSelect={onSelect}
                />
              ))}
            {column.isToday && nowOffset !== undefined && (
              <i className={styles.ttNow} style={{ top: `${nowOffset}%` }} />
            )}
          </div>
        ))}
        {foot && (
          <>
            <Text
              fz="calc(var(--type-tick-size) * var(--text))"
              c="muted"
              ta="center"
              p="space2"
              miw={0}
              className={styles.ttFootLabel}
            >
              {foot.label}
            </Text>
            {days.map((column) => (
              <Box
                p="space2"
                miw={0}
                className={clsx(styles.ttFoot, column.noClasses && styles.noClasses)}
                key={column.label}
              >
                {foot.cell(column)}
              </Box>
            ))}
          </>
        )}
      </div>
    </Stack>
  )
}

interface DayHeadProps {
  column: DayColumn
  /** Some day of the week has a notice, which takes a second line. */
  noticed: boolean
}

/** Today is the filled date and the now line; the column itself stays plain.
 * A planning week has no dates: its weekday name carries today. */
function DayHead({ column, noticed }: DayHeadProps) {
  const { label, date, isToday, calendarNotice, noClasses } = column
  return (
    <Group
      justify="center"
      gap="space3"
      wrap={noticed ? 'wrap' : 'nowrap'}
      p={noticed ? 'space2' : undefined}
      c="muted"
      className={clsx(styles.ttHead, noClasses && styles.noClasses)}
    >
      <Text component="b" size="sm" fw={600} c={isToday && !date ? 'accent' : 'ink'}>
        {t(dayShort[dayNames.indexOf(label)])}
      </Text>
      {date && (
        <Text
          component="small"
          size="xs"
          px={isToday ? 'space3' : undefined}
          bdrs="xl"
          className={clsx(isToday && styles.today)}
          title={date}
        >
          {Number(date.slice(-2))}
        </Text>
      )}
      {calendarNotice && (
        <Text
          component="span"
          fz="calc(var(--type-tick-size) * var(--text))"
          lh={1.4}
          ta="center"
          truncate
          flex="0 0 100%"
          miw={0}
          title={calendarNotice}
        >
          {calendarNotice}
        </Text>
      )}
    </Group>
  )
}

interface TeachingSlotProps {
  label: string
  /** The same cell a class there fills. */
  span: ReturnType<typeof rowSpan>
  active: boolean
  pick: (append: boolean) => void
  addEvent?: () => void
}

/** The free area of one teaching slot: a click looks for courses then. */
function TeachingSlot({ label, span, active, pick, addEvent }: TeachingSlotProps) {
  const append = t('timetable.slotAppendHint', {
    modifier: primaryModifierName(nativeOs()),
  })
  return (
    <ContextMenu
      actions={
        addEvent ? [{ label: t('timetable.addWeeklyEventHere'), run: addEvent }] : []
      }
    >
      <UnstyledButton
        className={clsx(styles.ttSlot, active && styles.active)}
        aria-pressed={active}
        aria-label={label}
        title={`${t('timetable.findCoursesAtThisTime')} · ${append}`}
        style={span}
        onClick={(event) => pick(event.metaKey || event.ctrlKey)}
      />
    </ContextMenu>
  )
}
