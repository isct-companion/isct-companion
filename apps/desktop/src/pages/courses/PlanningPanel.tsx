import { CloseButton, DataList, Group, Stack, Text, Title } from '@mantine/core'
import { useWindowEvent } from '@mantine/hooks'
import type { CSSProperties, ReactNode } from 'react'
import courseHue from '@app/features/courses/course-hue.module.scss'
import { dayShort } from '@app/features/timetable/timetable'
import { t } from '@app/i18n'
import { usePlanner } from './use-planner'
import styles from './courses.module.scss'

interface PlanningPanelProps {
  title: string
  subtitle: string
  instructor: string
  color?: string
  /** Where else the course opens, beside Close. */
  places?: ReactNode
  notice?: ReactNode
  children: ReactNode
  foot: ReactNode
}

/**
 * The Timetable's planning panel. A timetable course and a search result open
 * the same frame: the facts that decide a timetable, the syllabus, and the
 * action that changes the timetable. Studying the course lives in Lectures.
 */
export function PlanningPanel({
  title,
  subtitle,
  instructor,
  color,
  places,
  notice,
  children,
  foot,
}: PlanningPanelProps) {
  const { closePanel } = usePlanner()
  // Escape closes the panel unless an overlay above it takes the key first.
  // The listener goes with the page: a hidden Activity removes it.
  useWindowEvent('keydown', (event) => {
    if (event.key !== 'Escape' || event.defaultPrevented) return
    if (document.querySelector('[role="dialog"], [role="menu"], [role="listbox"]')) return
    closePanel()
  })
  return (
    <Stack
      component="aside"
      gap={0}
      className={styles.coursePanel}
      style={color ? ({ '--course': color } as CSSProperties) : undefined}
    >
      <Stack
        component="header"
        gap="space2"
        px="space7"
        pt="space4"
        pb="space6"
        className={courseHue.courseHue}
      >
        {/* Close stands by itself: only it leaves the course. The buttons'
            glyphs, not their boxes, end where the text column does. */}
        <Group gap="space3" wrap="nowrap" me="calc(-1 * var(--space-4))">
          <Text size="sm" flex={1} truncate className={styles.onHue}>
            {subtitle}
          </Text>
          {places && (
            <Group gap={0} wrap="nowrap" pe="space3" className={styles.coursePanelPlaces}>
              {places}
            </Group>
          )}
          <CloseButton aria-label={t('common.close')} onClick={closePanel} />
        </Group>
        <Title order={2} fz="xl" fw={600} lh={1.3}>
          {title}
        </Title>
        {instructor && (
          <Text size="sm" className={styles.onHue}>
            {instructor}
          </Text>
        )}
      </Stack>
      {notice}
      <div className={styles.coursePanelBody}>{children}</div>
      <Group component="footer" variant="foot">
        {foot}
      </Group>
    </Stack>
  )
}

interface FactProps {
  label: string
  children: ReactNode
}

/** One fact that decides a timetable, its lines under each other. */
export const Fact = ({ label, children }: FactProps) => (
  <DataList.Item>
    <DataList.ItemLabel>{label}</DataList.ItemLabel>
    <DataList.ItemValue flex={1} miw={0} fw={500}>
      <Stack gap="space3">{children}</Stack>
    </DataList.ItemValue>
  </DataList.Item>
)

export interface MeetingTime {
  day?: number
  time: string
  room: string
}

interface MeetingTimesProps {
  meetings: MeetingTime[]
}

/** When a course meets, each room said once under its times and each time once
 * after its days. */
export function MeetingTimes({ meetings }: MeetingTimesProps) {
  const rooms = new Map<string, Map<string, string[]>>()
  for (const { day, time, room } of meetings) {
    const times = rooms.get(room) ?? new Map<string, string[]>()
    const days = times.get(time) ?? []
    if (day) days.push(t(dayShort[day - 1]))
    rooms.set(room, times.set(time, days))
  }
  return [...rooms].map(([room, times]) => (
    <div key={room}>
      {[...times].map(([time, days]) => (
        <div key={time}>
          {days.join(' / ')} {time}
        </div>
      ))}
      {room && (
        <Text size="sm" c="muted">
          {room}
        </Text>
      )}
    </div>
  ))
}
