import { useEffect, useRef, useState } from 'react'
import { useDebouncedCallback } from '@mantine/hooks'
import { useTimetableViews, type WorkspaceOverview } from '@app/api/core-query'
import type { TermId } from '@app/lib/model'
import { courseActions } from '@app/stores/course-actions'
import { notify } from '@app/stores/notifications'

export type CoursePlanningTerm = ReturnType<typeof useCoursePlanningTerm>

/** The quarter the planner shows and the workspace view the shell renders
 * for it: a previewed quarter reads its cached timetable while the planner
 * is active. The shell owns it because the loading gate and Today read the
 * same view. */
export function useCoursePlanningTerm(
  overview: WorkspaceOverview | undefined,
  active: boolean
) {
  const [previewTerm, setPreviewTerm] = useState<TermId | null>(null)
  const courseViewTerm = previewTerm ?? overview?.coursesTerm
  const timetableViews = useTimetableViews(overview?.allTerms ?? [], active)
  const cachedTimetable = courseViewTerm ? timetableViews.get(courseViewTerm) : undefined
  useEffect(() => {
    if (previewTerm === overview?.coursesTerm) setPreviewTerm(null)
  }, [previewTerm, overview?.coursesTerm])

  const workspaceView = active ? (cachedTimetable?.overview ?? overview) : overview
  return { courseViewTerm, cachedTimetable, workspaceView, setPreviewTerm }
}

const BURST = 100

/** Shows a quarter at once and stores it as the one chosen: the first click
 * immediately, a burst after it as its last quarter. */
export function useSelectTerm(setPreviewTerm: CoursePlanningTerm['setPreviewTerm']) {
  const lastClick = useRef(-Infinity)
  const store = async (term: TermId) => {
    try {
      await courseActions.selectTerm(term)
    } catch (error) {
      setPreviewTerm((shown) => (shown === term ? null : shown))
      notify.error(error)
    }
  }
  const storeLast = useDebouncedCallback(store, { delay: BURST, flushOnUnmount: true })
  return (term: TermId) => {
    setPreviewTerm(term)
    const now = performance.now()
    const first = now - lastClick.current >= BURST
    lastClick.current = now
    storeLast(term)
    if (first) storeLast.flush()
  }
}
