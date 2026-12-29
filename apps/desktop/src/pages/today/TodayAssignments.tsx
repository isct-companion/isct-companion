import { useState, type CSSProperties } from 'react'
import {
  Box,
  Button,
  EmptyState,
  Group,
  NavLink,
  Stack,
  Text,
  Title,
} from '@mantine/core'
import clsx from 'clsx'
import { DueChip } from '@app/features/assignments/DueChip'
import { assignmentMenu } from '@app/features/assignments/marks'
import { submissionLabel } from '@app/lib/academic'
import { t } from '@app/i18n'
import { ContextMenu, MoreToggle, Skeleton, useReveal } from '@app/components/ui'
import type { Assignment } from '@app/lib/model'
import { formatJst, jstClock, monthDay, tokyoDate } from '@app/lib/civil-date'
import type { TaskView } from '@app/api/core-query'
import { CourseMark } from '@app/features/courses/CourseRow'
import { useOpenPage } from '@app/features/navigation'
import { useSettings } from '@app/stores/settings'
import { useSharedRecords } from '@app/stores/shared-records'
import { useOpenItem } from './use-open-item'
import styles from './today.module.scss'

/** Pieces of work shown before the rest fold. */
const SHOWN = 12

interface WorkDay {
  /** None for work without a deadline. */
  day?: string
  missed: boolean
  items: Assignment[]
}

/** Neighbours due the same day share one date. */
const byDay = (work: readonly Assignment[], tasks: TaskView | undefined) => {
  const days: WorkDay[] = []
  for (const assignment of work) {
    const due = tasks?.deadlines?.[assignment.id]
    const day = due && tokyoDate(new Date(due.at))
    const missed = due?.state === 'overdue'
    const last = days.at(-1)
    if (last && last.day === day && last.missed === missed) last.items.push(assignment)
    else days.push({ day, missed, items: [assignment] })
  }
  return days
}

interface TodayAssignmentsProps {
  tasks?: TaskView
  loading: boolean
}

/** The work to hand in, by the day it is due: the date leads as it does in
 * the week beside it, and work due the same day shares it. Core orders it. */
export function TodayAssignments({ tasks, loading }: TodayAssignmentsProps) {
  const { locale } = useSettings()
  const { openAssignments } = useOpenPage()
  const { assignments } = useSharedRecords()
  const reveal = useReveal(loading)
  const [expanded, setExpanded] = useState(false)
  const byId = new Map(assignments.map((item) => [item.id, item]))
  const work = (tasks?.todayIds ?? []).flatMap((id) => byId.get(id) ?? [])
  const days = byDay(expanded ? work : work.slice(0, SHOWN), tasks)
  return (
    <Box component="section" pt="space10" pb="space4" data-today-section="assignments">
      <Group component="header" gap="space3" mb="space2">
        <Title order={2} size="h3">
          {t('common.assignments')}
        </Title>
        <Text component="span" size="xs" c="muted" me="auto">
          {work.length || t('today.allClear')}
        </Text>
        <Button variant="subtle" onClick={openAssignments}>
          {t('common.allAssignments')} ›
        </Button>
      </Group>
      {loading && <Skeleton count={3} />}
      {!loading && work.length === 0 && (
        <EmptyState size="sm" description={t('today.nothingDueThisWeek')} />
      )}
      {!loading && work.length > 0 && (
        <div className={reveal}>
          {days.map(({ day, missed, items }) => (
            <div className={styles.workDay} key={`${day}:${items[0].id}`}>
              <Stack
                gap={0}
                pt="space2"
                className={clsx(styles.workDate, missed && styles.missed)}
              >
                <b>{day ? monthDay(day) : '—'}</b>
                {day && <small>{formatJst(day, locale, { weekday: 'short' })}</small>}
              </Stack>
              <div>
                {items.map((item) => (
                  <WorkRow key={item.id} assignment={item} tasks={tasks} />
                ))}
              </div>
            </div>
          ))}
          {work.length > SHOWN && (
            <MoreToggle
              open={expanded}
              count={work.length - SHOWN}
              onToggle={() => setExpanded((value) => !value)}
            />
          )}
        </div>
      )}
    </Box>
  )
}

interface WorkRowProps {
  assignment: Assignment
  tasks?: TaskView
}

function WorkRow({ assignment, tasks }: WorkRowProps) {
  const { courses } = useSharedRecords()
  const { openAssignment } = useOpenItem()
  const course = courses.find((item) => item.id === assignment.courseId)
  const due = tasks?.deadlines?.[assignment.id]
  const state = tasks?.states?.[assignment.id]
  const description = [
    assignment.pinned && t('common.pinned'),
    course?.title ?? 'LMS',
    // Open work is what this list is for; only another status is said.
    assignment.submission !== 'open' && submissionLabel(assignment, t, state),
  ]
  return (
    <ContextMenu actions={assignmentMenu(assignment, state)}>
      <NavLink
        component="button"
        type="button"
        className={styles.workRow}
        style={{ '--course': course?.color } as CSSProperties}
        leftSection={<CourseMark />}
        label={assignment.title}
        description={description.filter(Boolean).join(' · ')}
        rightSection={
          due && (
            <Stack gap={0} align="flex-end">
              <DueChip due={due} brief />
              {/* A deadline at 0:00 ends the night before its date. */}
              <Text component="time" size="xs" c="muted">
                {jstClock(new Date(due.at))}
              </Text>
            </Stack>
          )
        }
        onClick={() => openAssignment(assignment.id)}
      />
    </ContextMenu>
  )
}
