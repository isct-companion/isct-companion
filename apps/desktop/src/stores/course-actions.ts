import type { CoreWorkspaceCommit } from '@app/lib/workspace-intents'
import { workspaceActions } from './workspace'

type Commit = Promise<CoreWorkspaceCommit>

/** What a person does to the courses on their timetable. Each resolves once
 * Core stored it; the caller shows a failure (`attempt`). */
export const courseActions = {
  addFromCatalog: (offeringIds: string[]): Commit =>
    workspaceActions.mutate({ kind: 'addCatalogCourses', offeringIds }),
  undoAddFromCatalog: (offeringIds: string[]): Commit =>
    workspaceActions.mutate({ kind: 'undoCatalogCourses', offeringIds }),
  /** Only a plan leaves; the school keeps its own courses. */
  removePlan: (courseId: string, termId: string): Commit =>
    workspaceActions.mutate({
      kind: 'removeCatalogPlans',
      courseIds: [courseId],
      termId,
    }),
  setOnTimetable: (courseId: string, onTimetable: boolean): Commit =>
    workspaceActions.mutate({ kind: 'setCourseOnTimetable', courseId, onTimetable }),
}
