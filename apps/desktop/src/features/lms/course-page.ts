import { createContext, use } from 'react'
import type { Course } from '@app/lib/model'
import type { CourseEntry } from './course-entry'
import type { CourseView } from './use-course-view'
import type { LmsReaderState } from './use-lms-reader'

/** What the parts of one open course share. A context, not a store: Lecture
 * Desk keeps two courses mounted, each with its own. */
interface CoursePage {
  course: Course
  /** The course on LMS; undefined when it is not there. */
  lmsCourseId?: number
  entry: CourseEntry
  view: CourseView
  reader: LmsReaderState
  /** Shows the teacher's own text rather than the preferred language. */
  original: boolean
}

export const CoursePageContext = createContext<CoursePage | null>(null)

export function useCoursePage(): CoursePage {
  const page = use(CoursePageContext)
  if (!page) throw new Error('useCoursePage outside LmsWorkspace')
  return page
}
