import { Badge, Box, Button, EmptyState, Group, NavLink, Text } from '@mantine/core'
import { CalendarDays } from 'lucide-react'
import type { CSSProperties } from 'react'
import { scheduleQuery } from '@app/api/core-query'
import { desktopBridge } from '@app/api/desktop-bridge'
import { CourseMark } from '@app/features/courses/CourseRow'
import { useOpenPage } from '@app/features/navigation'
import { dayShort } from '@app/features/timetable/timetable'
import { t } from '@app/i18n'
import { DAYS } from '@app/lib/course-query'
import type { Course, TermId } from '@app/lib/model'
import { notify } from '@app/stores/notifications'
import { usePlanner } from './use-planner'

const KYOMU_REGISTRATION =
  'https://kyomu0.gakumu.titech.ac.jp/Titech/Student/%E7%A7%91%E7%9B%AE%E7%94%B3%E5%91%8A/PID1_0.aspx'

const periodSpan = (periods: readonly number[]) =>
  `${Math.min(...periods)}-${Math.max(...periods)}`

/** When a course meets, in the timetable's own terms: `Mon · Thu 3-4`. */
const meets = (course: Course) => {
  const slots = course.meetings.filter((meeting) => meeting.days.length)
  if (!slots.length) return t('timetable.intensiveUnscheduled')
  return slots
    .map(({ days, periods, startTime }) => {
      const names = days.map((day) => t(dayShort[day - 1])).join(' · ')
      return `${names} ${periods.length ? periodSpan(periods) : startTime}`
    })
    .join(', ')
}

/** Weekly classes, then those without a time, then what is only planned. */
const rank = ({ course, planned }: { course: Course; planned: boolean }) => {
  if (planned) return 2
  return course.meetings.length ? 0 : 1
}

/** One course of the queue 教務Web registration works through. */
const registrationItem = (course: Course, quarter: string) => {
  const meeting = course.meetings.find((item) => item.days.length && item.periods.length)
  const day = meeting?.days[0]
  const time =
    meeting && day
      ? `${DAYS[day - 1]}${periodSpan(meeting.periods)}`
      : t('timetable.intensiveUnscheduled')
  const offeringId = course.offeringId ?? ''
  return {
    offeringId: /^\d{9}$/.test(offeringId) ? offeringId : '',
    code: course.code.slice(0, 32),
    title: course.title.slice(0, 200),
    day,
    slot: `${quarter} ${time}`,
  }
}

const queueRegistration = async (term: TermId) => {
  const courses = await scheduleQuery({ kind: 'scheduledCourses', term })
  const items = courses
    .filter((course) => course.code)
    .slice(0, 40)
    .map((course) => registrationItem(course, term.slice(5)))
  await desktopBridge.setKyomuGuide(items)
}

/** The courses on the quarter's timetable, each opening its details. It
 * holds the side panel until a search takes it. */
export function QuarterRoster() {
  const { term, overview, planning, panel, openCourse } = usePlanner()
  const { openWeb } = useOpenPage()
  const enrolled = new Set(overview.enrolledCourseIds)
  const clashing = new Set(planning?.conflicts.map((conflict) => conflict.courseId))
  const rows = overview.courses
    .map((course) => ({
      course,
      planned: !enrolled.has(course.id),
      clashes: clashing.has(course.id),
    }))
    .sort((a, b) => rank(a) - rank(b))
  const plannedCount = rows.filter((row) => row.planned).length

  const register = async () => {
    // The page is of use without the queue.
    await queueRegistration(term).catch(notify.error)
    openWeb(KYOMU_REGISTRATION, 'timetable')
  }

  return (
    <>
      <Box flex={1} mih={0} px="space4" py="space3" style={{ overflowY: 'auto' }}>
        {rows.length === 0 && (
          <EmptyState
            icon={<CalendarDays />}
            description={t('lectures.noCoursesThisTermYet')}
          />
        )}
        {rows.map(({ course, planned, clashes }) => (
          <NavLink
            component="button"
            type="button"
            data-roster-row
            key={course.id}
            style={{ '--course': course.color } as CSSProperties}
            // Planned only: an outline, as the timetable draws it.
            leftSection={<CourseMark outlined={planned} />}
            label={course.title}
            description={`${meets(course)} · ${t('courses.creditTotal', { count: course.credits })}`}
            rightSection={
              <Group component="span" gap="space2">
                {clashes && <Badge color="danger">{t('courses.timeConflict')}</Badge>}
                {planned && <Badge variant="outline">{t('timetable.planned')}</Badge>}
              </Group>
            }
            active={panel?.kind === 'course' && panel.id === course.id}
            onClick={() => openCourse(course.id, 'timetable')}
          />
        ))}
      </Box>
      <Group component="footer" variant="foot">
        <Text size="sm" c="muted" me="auto">
          {plannedCount > 0 && t('courses.plannedCount', { count: plannedCount })}
        </Text>
        <Button
          variant={plannedCount > 0 ? 'filled' : 'light'}
          title={t('courses.openWebRegistrationWithThis')}
          onClick={() => void register()}
        >
          {t('courses.register')}
        </Button>
      </Group>
    </>
  )
}
