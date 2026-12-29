import { createContext, use, useState } from 'react'
import { useScheduleQuery, type WorkspaceOverview } from '@app/api/core-query'
import type { FinderRowView } from '@app/api/finder-query'
import { courseActions } from '@app/stores/course-actions'
import { notify } from '@app/stores/notifications'
import { useSelectTerm, type CoursePlanningTerm } from './use-course-planning-term'
import { useFinder } from './use-finder'

/** The side of the page a panel covers. */
type PanelSide = 'timetable' | 'list'

/** Details open over the side opposite the course clicked, which stays in
 * sight: the timetable's over the list, the list's over the timetable. Opening
 * one closes the other. */
type Panel = { over: PanelSide } & (
  { kind: 'course'; id: string } | { kind: 'offering'; row: FinderRowView }
)

export interface PlannerOptions {
  quarter: CoursePlanningTerm
  /** Core's view of the quarter shown. */
  overview: WorkspaceOverview
  active: boolean
  /** A new visit to the page starts with the search closed. */
  locationKey: string
}

/** What the planner's parts share: the quarter shown, its one finder, and
 * what is open over it. The page owns it; its parts read `usePlanner`. */
export function usePlannerState({
  quarter,
  overview,
  active,
  locationKey,
}: PlannerOptions) {
  const term = quarter.courseViewTerm ?? overview.coursesTerm
  const year = Number(term.slice(0, 4))
  const session = JSON.stringify([locationKey, term])
  const [searchSession, setSearchSession] = useState<string | null>(null)
  const searching = searchSession === session
  // The search panel and the timetable's slot highlight read the same Core
  // request. A quarter starts from the person's own department.
  const finder = useFinder({
    year,
    term,
    session,
    enabled: active && searching,
    defaultKeys: overview.defaultFinderKeys,
  })

  const cachedPlanning = quarter.cachedTimetable?.planning
  const read = useScheduleQuery({ kind: 'planningWeek', term }, !cachedPlanning)
  const planning = cachedPlanning ?? (read.pending ? undefined : read.value)

  const [panel, setPanel] = useState<Panel | null>(null)
  const [panelTerm, setPanelTerm] = useState(term)
  if (panelTerm !== term) {
    setPanelTerm(term)
    setPanel(null)
  }

  const showTerm = useSelectTerm(quarter.setPreviewTerm)
  /** Closes a course's panel, unless another has been opened since. */
  const closeCourse = (courseId: string) =>
    setPanel((shown) =>
      shown?.kind === 'course' && shown.id === courseId ? null : shown
    )
  return {
    term,
    year,
    session,
    overview,
    planning,
    finder,
    searching,
    panel,
    selectTerm: (next: typeof term) => {
      setSearchSession(null)
      showTerm(next)
    },
    startSearch: () => setSearchSession(session),
    closeSearch: () => {
      finder.type('', false)
      setSearchSession(null)
    },
    openCourse: (id: string, over: PanelSide) => setPanel({ kind: 'course', id, over }),
    openOffering: (row: FinderRowView) =>
      setPanel({ kind: 'offering', row, over: 'timetable' }),
    closePanel: () => setPanel(null),
    canRemovePlan: (courseId: string) =>
      overview.term === term && Boolean(overview.placements[courseId]?.canRemovePlan),
    removePlan: async (courseId: string) => {
      try {
        await courseActions.removePlan(courseId, term)
        closeCourse(courseId)
      } catch (error) {
        notify.error(error)
      }
    },
    setOnTimetable: async (courseId: string, onTimetable: boolean) => {
      try {
        await courseActions.setOnTimetable(courseId, onTimetable)
        closeCourse(courseId)
      } catch (error) {
        notify.error(error)
      }
    },
  }
}

export const PlannerContext = createContext<ReturnType<typeof usePlannerState> | null>(
  null
)

export function usePlanner() {
  const planner = use(PlannerContext)
  if (!planner) throw new Error('usePlanner outside CoursePlanningPage')
  return planner
}
