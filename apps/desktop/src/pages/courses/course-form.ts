import type { InstructionLanguage, IntensiveSchedule, Meeting } from '@app/lib/model'
import type { ClassSlot } from '@app/lib/timetable-layout'

/** One meeting in the form. `slot` is a class slot's label, `custom`, or the
 * periods of a meeting that spans several slots. */
export interface MeetingRow {
  days: number[]
  periods: number[]
  slot: string
  startTime: string
  endTime: string
  room: string
}

const slotOf = ({ periods }: Meeting, slots: readonly ClassSlot[]) =>
  slots.find(
    (slot) =>
      periods.length === slot.periods.length &&
      periods.every((period, index) => period === slot.periods[index])
  )

export const rowFromMeeting = (
  meeting: Meeting,
  slots: readonly ClassSlot[]
): MeetingRow => {
  const slot = slotOf(meeting, slots)
  const ownSlot = meeting.periods.length
    ? `periods:${meeting.periods.join(',')}`
    : 'custom'
  return {
    days: [...meeting.days],
    periods: [...meeting.periods],
    slot: slot?.label ?? ownSlot,
    startTime: slot?.start ?? meeting.startTime,
    endTime: slot?.end ?? meeting.endTime,
    room: meeting.room,
  }
}

export const inSlot = (row: MeetingRow, slot: ClassSlot): MeetingRow => ({
  ...row,
  slot: slot.label,
  periods: [...slot.periods],
  startTime: slot.start,
  endTime: slot.end,
})

export const blankRow = (slots: readonly ClassSlot[]): MeetingRow =>
  inSlot(
    { days: [], periods: [], slot: 'custom', startTime: '', endTime: '', room: '' },
    slots[0]
  )

/** The dates of a course without a weekly slot; blank until any are set. */
export interface IntensiveValues {
  from: string
  to: string
  /** The periods of an ordinary day. */
  first: number
  last: number
  days: NonNullable<IntensiveSchedule['days']>
}

export const intensiveValues = (schedule?: IntensiveSchedule): IntensiveValues => ({
  from: schedule?.from ?? '',
  to: schedule?.to ?? '',
  first: schedule?.periods[0] ?? 1,
  last: schedule?.periods[1] ?? 6,
  days: schedule?.days ?? [],
})

/** What the course form holds. */
export interface CourseValues {
  title: string
  code: string
  instructor: string
  credits: number
  language: InstructionLanguage
  color: string
  url: string
  /** Undefined until the person chooses. */
  onTimetable?: boolean
  meetings: MeetingRow[]
  intensive: IntensiveValues
}

export const meetingFromRow = (row: MeetingRow): Meeting => ({
  days: row.days,
  periods: [...row.periods],
  startTime: row.startTime,
  endTime: row.endTime,
  room: row.room.trim(),
})
