import type { CoreWorkspaceCommit } from '@app/lib/workspace-intents'
import { workspaceActions } from './workspace'

/** What a person can say about an assignment on their own lists. */
export type AssignmentMark = 'hidden' | 'pinned' | 'done'

/** Resolves once Core stored it; the caller shows a failure (`attempt`). */
export const assignmentActions = {
  mark: (
    assignmentId: string,
    mark: AssignmentMark,
    on: boolean
  ): Promise<CoreWorkspaceCommit> =>
    workspaceActions.mutate({ kind: 'setAssignmentMark', assignmentId, [mark]: on }),
}
