import { Badge, UnstyledButton } from '@mantine/core'
import clsx from 'clsx'
import { MapPin } from 'lucide-react'
import type { CSSProperties, MouseEvent } from 'react'
import { ContextMenu } from '@app/components/ui'
import { GuideTip } from '@app/features/guide/guide'
import type { TimetableAxis } from '@app/generated/persistence'
import { t } from '@app/i18n'
import { alternationLabel } from '@app/lib/alternation'
import { periodsLabel } from '@app/lib/periods'
import { axisPosition } from '@app/lib/timetable-layout'
import { zoomFrom } from './course-zoom'
import type { Block, BlockAction, BlockHalf } from './block'
import styles from './timetable.module.scss'

/** Where the block stands in its day. Core snaps one timed inside periods to
 * the periods it touches and gives overlapping blocks side-by-side lanes. */
const placeOf = ({ block, side }: BlockHalf, axis: TimetableAxis): CSSProperties => {
  const { startTime, endTime } = block.grid ?? block
  const { lane, lanes } = block.grid ?? { lane: 0, lanes: 1 }
  const { topPercent, heightPercent } = axisPosition(axis, startTime, endTime)
  return {
    // A 2px gutter keeps the card off the row rules.
    top: `calc(${topPercent}% + 2px)`,
    height: `calc(${heightPercent}% - 4px)`,
    ...(side === 'left' && { right: 'calc(50% + 1px)' }),
    ...(side === 'right' && { left: 'calc(50% + 1px)' }),
    // Overlapping blocks share the column, 1px apart.
    ...(lanes > 1 && {
      left: `calc(${(lane / lanes) * 100}% + 1px)`,
      right: `calc(${((lanes - lane - 1) / lanes) * 100}% + 1px)`,
    }),
  }
}

const joined = (parts: (string | null | undefined | false)[]) =>
  parts.filter(Boolean).join(' · ')

/** The line under the title: what differs from the grid, else the room. */
const secondLine = (block: Block, times: string, snapped: boolean) => {
  if (block.cancelled) return t('common.noClass')
  if (snapped) return times
  return block.usualRoom ? undefined : block.roomLabel
}

interface TimetableBlockProps extends BlockHalf {
  axis: TimetableAxis
  /** The class on now, or next. */
  lead?: boolean
  zoom?: boolean
  actions?: BlockAction[]
  /** Carries the tip about the right-click marks. */
  tip: boolean
  onSelect?: (block: Block) => void
}

/** One class, event or exam on the week. */
export function TimetableBlock({
  block,
  side,
  axis,
  lead,
  zoom,
  actions = [],
  tip,
  onSelect,
}: TimetableBlockProps) {
  const { grid, usualRoom } = block
  const times = `${block.startTime}–${block.endTime}`
  const snapped = Boolean(
    grid && (grid.startTime !== block.startTime || grid.endTime !== block.endTime)
  )
  const line = secondLine(block, times, snapped)
  // An exam can need its actual times and a room notice together: the notice
  // is then a pin beside the title.
  const pinned = snapped && Boolean(usualRoom)
  const examTag = t(block.quiz ? 'common.quiz' : 'common.exam')
  const exam = block.kind === 'exam' && !block.cancelled
  // The block's own title explains the marks: one hint per block, none nested
  // inside it.
  const summary = joined([
    block.title,
    block.subtitle,
    snapped ? times : (periodsLabel(block.periods) ?? times),
    block.roomLabel,
    usualRoom && t('timetable.notTheUsualRoom', { room: usualRoom }),
    block.sourceChanged && t('exam.thePublishedTimetableChangedAfter'),
  ])
  const pinnedLabel = joined([
    examTag,
    summary,
    block.sourceChanged && t('common.timetableChanged'),
  ])

  const select = (event: MouseEvent<HTMLButtonElement>) => {
    if (zoom && block.kind === 'course') zoomFrom(event.currentTarget)
    onSelect?.(block)
  }

  const button = (
    <UnstyledButton
      className={clsx(
        styles.ttBlock,
        styles[block.kind],
        block.dim && styles.dim,
        block.planned && styles.planned,
        block.cancelled && styles.cancelled,
        block.quiz && styles.quiz,
        pinned && styles.ttBlockCompactNotice,
        lead && styles.lead
      )}
      style={
        { '--course': block.color, ...placeOf({ block, side }, axis) } as CSSProperties
      }
      title={summary}
      aria-label={pinned ? pinnedLabel : undefined}
      onClick={select}
    >
      <b>
        {/* Before the title, so a short block still reads as an exam. */}
        {exam && <span className={styles.ttExamTag}>{examTag}</span>}
        {block.sourceChanged && <span className={styles.ttSourceChanged}>!</span>}
        {exam && pinned && <MapPin className={styles.ttRoomNotice} aria-hidden />}
        {block.title}
      </b>
      {line && <small className={styles.ttRoom}>{line}</small>}
      {usualRoom && !pinned && (
        <Badge color="warn" className={clsx(styles.ttRoom, styles.ttRoomElsewhere)}>
          {block.roomLabel}
        </Badge>
      )}
      {block.alternation && (
        <small className={styles.ttAlternation}>
          {alternationLabel(block.alternation)}
        </small>
      )}
      {block.subtitle && !pinned && (
        <span className={styles.ttCode}>{block.subtitle}</span>
      )}
    </UnstyledButton>
  )
  return (
    <ContextMenu actions={actions}>
      {tip ? (
        <GuideTip id="timetable-marks" text="timetable.rightClickAClassTo">
          {button}
        </GuideTip>
      ) : (
        button
      )}
    </ContextMenu>
  )
}
