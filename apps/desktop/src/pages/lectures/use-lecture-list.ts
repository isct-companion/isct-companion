import { useRef, useState, type AnimationEvent } from 'react'
import { useScheduleQueries, useScheduleQuery } from '@app/api/core-query'
import type { CourseEntry } from '@app/features/lms'
import { useOpenPage } from '@app/features/navigation'
import { useClock } from '@app/hooks/use-clock'
import { useEntrance } from '@app/hooks/use-entrance'
import type { TermId } from '@app/lib/model'
import { useAssignmentsRequest } from '@app/stores/assignments-request'
import { useSharedRecords } from '@app/stores/shared-records'

export type LectureListState = ReturnType<typeof useLectureList>
export type LectureMode = 'lectures' | 'assignments'

interface LectureListOptions {
  active: boolean
  todayTerm: TermId
  entry: CourseEntry | null
}

/** What Lecture Desk lists: a quarter's lectures or its assignments, or the
 * assignments of every quarter, narrowed by a search. */
export function useLectureList({ active, todayTerm, entry }: LectureListOptions) {
  const { courses } = useSharedRecords()
  const { switchLecture } = useOpenPage()
  const assignmentsAsked = useAssignmentsRequest(({ at }) => at)

  // The quarter shown here is browsed on its own; it starts at the current one.
  const [term, setTerm] = useState(todayTerm)
  const [mode, setMode] = useState<LectureMode>('lectures')
  const [allQuarters, setAllQuarters] = useState(false)
  const [query, setQuery] = useState('')
  const [entering, setEntering] = useState<string | null>(null)
  const chosenHere = useRef(false)
  const shownTerm = mode === 'assignments' && allQuarters ? null : term
  const searching = Boolean(query.trim())

  useEntrance(todayTerm, () => setTerm(todayTerm))
  // Only a new request switches; a quarter change keeps the chosen mode.
  useEntrance(assignmentsAsked, () => {
    setMode('assignments')
    setAllQuarters(true)
    setQuery('')
    setTerm(todayTerm)
  })
  // Only a new navigation selects its quarter, and its mode unless it was
  // chosen here: the work due on a lecture opens without leaving the list. A
  // lecture chosen here also enters its pane; one opened from another page
  // arrives with that page's transition instead.
  useEntrance(entry?.request, () => {
    if (!entry) return
    if (chosenHere.current) setEntering(entry.courseId)
    else setMode(entry.assignmentId ? 'assignments' : 'lectures')
    chosenHere.current = false
    setAllQuarters(entry.term === null)
    setQuery('')
    const target =
      entry.term ?? courses.find((course) => course.id === entry.courseId)?.termId
    if (entry.term !== null && target) setTerm(target as TermId)
  })

  const now = useClock(active)
  const lists = useScheduleQueries([
    { kind: 'lectureList', term, now },
    { kind: 'taskView', now },
  ])
  const [schedule, taskView] = lists.value ?? []
  const found = useScheduleQuery(
    { kind: 'lectureSearch', term: shownTerm, query },
    searching
  ).value
  const lectures = schedule?.courses ?? []

  const choose = (courseId: string, assignmentId?: string) => {
    setQuery('')
    chosenHere.current = true
    switchLecture(courseId, { assignmentId, term: shownTerm })
  }
  const changeTerm = (next: TermId | null) => {
    setQuery('')
    setAllQuarters(next === null)
    if (next !== null) setTerm(next)
  }
  const changeMode = (next: LectureMode) => {
    setMode(next)
    setQuery('')
  }
  const endEntrance = (event: AnimationEvent) => {
    if (event.target === event.currentTarget) setEntering(null)
  }
  return {
    now,
    mode,
    changeMode,
    /** Null for every quarter. */
    shownTerm,
    terms: schedule?.allTerms.length ? schedule.allTerms : [todayTerm],
    changeTerm,
    query,
    setQuery,
    searching,
    /** Nothing read yet: the list draws placeholders, not "no lectures". */
    loading: lists.pending && !lists.value,
    /** The quarter has lectures, whatever the search leaves of them. */
    hasLectures: lectures.length > 0,
    lectures: searching
      ? lectures.filter((course) => found?.courseIds.includes(course.id))
      : lectures,
    nextByCourse: schedule?.nextByCourse,
    taskView,
    assignmentGroups: shownTerm ? taskView?.byTerm[shownTerm] : taskView?.record,
    foundAssignments: found?.assignmentIds,
    choose,
    /** The lecture whose pane is entering. */
    entering,
    endEntrance,
  }
}
