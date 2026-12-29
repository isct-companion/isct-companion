import { useCallback, useMemo } from 'react'
import { useNavigate, type NavigateOptions, type To } from 'react-router'
import { paths } from '@app/lib/paths'
import type { Section } from '@app/lib/route-contract'
import { assignmentsRequest } from '@app/stores/assignments-request'
import { webRequest, type WebRequest } from '@app/stores/web-request'
import type { CourseEntry } from './lms/course-entry'
import { clearZoom, zoomArmed } from './timetable/course-zoom'

/**
 * Page changes switch at once and the new page enters by CSS
 * (`data-page-enters`, shell.module.scss). React's <ViewTransition> would hold
 * the next page change until the running one ends and cancel a course zoom,
 * so only that zoom asks for a View Transition. Any other navigation ends the
 * zoom that is still paired.
 */
export function usePageNavigate() {
  const navigate = useNavigate()
  return useCallback(
    (to: To, options?: NavigateOptions) => {
      if (!options?.viewTransition) clearZoom()
      return navigate(to, options)
    },
    [navigate]
  )
}

/** Opens a section of Settings from wherever a page or a dialog offers it. */
export function useOpenSettings() {
  const navigate = usePageNavigate()
  return useCallback(
    (section: Section) => void navigate(paths.settings(section)),
    [navigate]
  )
}

type LectureContext = Omit<CourseEntry, 'courseId' | 'request'>

/** Opens what another page shows, wherever it is offered. */
export function useOpenPage() {
  const navigate = usePageNavigate()
  return useMemo(() => {
    const openCourse = (
      courseId: string,
      context: LectureContext | undefined,
      viewTransition: boolean
    ) => {
      const { assignmentId, ...lectureContext } = context ?? {}
      void navigate(paths.lectures(courseId, assignmentId), {
        state: { lectureRequest: Date.now(), lectureContext },
        viewTransition,
      })
    }
    return {
      /** A lecture on Lecture Desk, optionally at one assignment. */
      openLecture: (courseId: string, context?: LectureContext) =>
        openCourse(courseId, context, zoomArmed()),
      /** Another lecture from within Lecture Desk, where only its pane enters. */
      switchLecture: (courseId: string, context?: LectureContext) =>
        openCourse(courseId, context, false),
      /** Every quarter's assignments on Lecture Desk. */
      openAssignments: () => {
        assignmentsRequest.open()
        void navigate(paths.lectures())
      },
      openExam: (key: string, term: string) =>
        void navigate(paths.exam(key, term), { state: { lectureRequest: Date.now() } }),
      openPastExams: (courseId: string) =>
        void navigate(paths.pastExams(courseId), { state: { pastExamsShortcut: true } }),
      /** A school page in Web; Back there returns to `from`. */
      openWeb: (url: string, from: WebRequest['from'] = 'home') => {
        webRequest.open(url, from)
        void navigate(paths.web())
      },
    }
  }, [navigate])
}
