import { lazy, Suspense, type ReactNode } from 'react'
import { useRecords } from '@app/api/records'
import { TitleRow } from '@app/components/TitleRow'
import type { CourseEntry } from '@app/features/lms'
import { useSharedRecords } from '@app/stores/shared-records'
import { lmsCourseOf } from './lms-course'

const LmsWorkspace = lazy(() =>
  import('@app/features/lms').then((module) => ({ default: module.LmsWorkspace }))
)

interface LecturePaneProps {
  entry: CourseEntry
  active: boolean
  /** What the title row starts with while the list is folded away. */
  start?: ReactNode
}

/** One open lecture. */
export function LecturePane({ entry, active, start }: LecturePaneProps) {
  const { courses, lmsCourses } = useSharedRecords()
  const materials = useRecords(['materials'])?.materials
  const course = courses.find((item) => item.id === entry.courseId)
  if (!course) return null
  // The course's own title row, so nothing jumps under the window buttons
  // while its content and the workspace's code load.
  const opening = (
    <TitleRow>
      {start}
      <h1>{course.title}</h1>
    </TitleRow>
  )
  if (!materials) return opening
  return (
    <Suspense fallback={opening}>
      <LmsWorkspace
        course={course}
        lmsCourseId={lmsCourseOf(lmsCourses, course)?.lmsId}
        materials={materials}
        entry={entry}
        active={active}
        start={start}
      />
    </Suspense>
  )
}
