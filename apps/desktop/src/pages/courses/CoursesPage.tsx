import type { ReactNode } from 'react'
import { Flex, Stack } from '@mantine/core'
import { ResizableWorkspace } from '@app/components/ResizableWorkspace'
import { TitleRow } from '@app/components/TitleRow'
import { t } from '@app/i18n'
import { useSharedRecords } from '@app/stores/shared-records'
import { CourseFinder } from './CourseFinder'
import { CoursePanel } from './CoursePanel'
import { OfferingPanel } from './OfferingPanel'
import { QuarterTimetable } from './QuarterTimetable'
import { TimetableBar } from './TimetableBar'
import { usePlanner } from './use-planner'
import styles from './courses.module.scss'

/** Covers one side of the planner while open. */
const SidePanel = ({ children }: { children: ReactNode }) => (
  <Flex pos="absolute" inset={0} className={styles.coursesSidePanel}>
    {children}
  </Flex>
)

/**
 * Timetable on the left; on the right the quarter's courses, or a syllabus
 * search. Clicking a course opens its details over the other side; removing
 * happens there, so a stray click on the timetable never deletes anything.
 */
export function CoursesPage() {
  const { panel, session, finder } = usePlanner()
  const { courses } = useSharedRecords()
  const course =
    panel?.kind === 'course' ? courses.find(({ id }) => id === panel.id) : undefined
  // Shown as the finder has it now (a language change re-reads it); the row
  // as clicked only once it has left the results.
  const offering =
    panel?.kind === 'offering'
      ? (finder.rows.find((row) => row.course.id === panel.row.course.id) ?? panel.row)
      : undefined
  const details = (course || offering) && (
    <SidePanel>
      {course && <CoursePanel key={course.id} course={course} />}
      {offering && <OfferingPanel key={offering.course.id} row={offering} />}
    </SidePanel>
  )
  return (
    <Stack variant="column" gap={0} data-quarter-page>
      <TitleRow nav>
        <h1 title={t('courses.planCoursesForThisQuarter')}>{t('common.timetable')}</h1>
      </TitleRow>
      <TimetableBar />
      <ResizableWorkspace
        id="planner"
        enabled
        secondSize="44%"
        firstMin="40%"
        secondMin={280}
        secondMax="55%"
      >
        <Stack gap={0} pos="relative" className={styles.coursesLeft}>
          <QuarterTimetable />
          {panel?.over === 'timetable' && details}
        </Stack>
        <Stack gap={0} pos="relative" className={styles.coursesSide}>
          <CourseFinder key={session} />
          {panel?.over === 'list' && details}
        </Stack>
      </ResizableWorkspace>
    </Stack>
  )
}
