import type { RecentKind, RoomScope, SessionMark } from '@app/generated/persistence'
import type { CoreWorkspaceCommit } from '@app/lib/workspace-intents'
import { workspaceActions } from './workspace'

type Commit = Promise<CoreWorkspaceCommit>

/** What a person says about one class or exam in the week. */
export const sessionActions = {
  mark: (key: string, mark: SessionMark): Commit =>
    workspaceActions.mutate({ kind: 'markSession', key, mark }),
  undoMark: (key: string): Commit =>
    workspaceActions.mutate({ kind: 'undoMarkSession', key }),
  /** An empty room follows the school, or the weekly room. */
  setRoom: (key: string, room: string, scope: RoomScope): Commit =>
    workspaceActions.mutate({ kind: 'setClassRoom', key, room, scope }),
}

/** The new grades and materials under the week. */
export const recentActions = {
  markSeen: (list: RecentKind, id: string): Commit =>
    workspaceActions.mutate({ kind: 'markRecentSeen', list, id }),
  markAllSeen: (): Commit => workspaceActions.mutate({ kind: 'markAllRecentSeen' }),
}
