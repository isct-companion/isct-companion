import { useOpenHint } from '@app/hooks/use-open-hint'
import { CoursesPage } from './CoursesPage'
import { PlannerContext, usePlannerState, type PlannerOptions } from './use-planner'

/** The Courses route: quarter planning, the one course finder, and the
 * course and offering panels. Its editors open through `courseEditors`. */
export function CoursePlanningPage(props: PlannerOptions) {
  const planner = usePlannerState(props)
  useOpenHint(
    props.active && planner.searching ? { kind: 'finder', year: planner.year } : null
  )
  return (
    <PlannerContext value={planner}>
      <CoursesPage />
    </PlannerContext>
  )
}
