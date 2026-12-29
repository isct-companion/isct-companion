import type { PersonalEvent } from '@app/lib/model'
import { editedRow, type CoreWorkspaceCommit } from '@app/lib/workspace-intents'
import { workspaceActions } from './workspace'

type Commit = Promise<CoreWorkspaceCommit>

export type EventDraft = Pick<
  PersonalEvent,
  'title' | 'room' | 'days' | 'startTime' | 'endTime' | 'color'
>

/** What a person does to their weekly events. Each resolves once Core stored
 * it; the caller shows a failure (`attempt`). */
export const eventActions = {
  save: (draft: EventDraft, termId: string, edited?: PersonalEvent): Commit =>
    workspaceActions.mutate({
      kind: 'saveEvent',
      draft,
      termId,
      editing: edited && editedRow(edited),
    }),
  delete: (event: PersonalEvent): Commit =>
    workspaceActions.mutate({ kind: 'deleteEvent', event: editedRow(event) }),
  /** Copies one quarter's weekly events into another. */
  copy: (fromTermId: string, termId: string): Commit =>
    workspaceActions.mutate({ kind: 'copyEvents', fromTermId, termId }),
}
