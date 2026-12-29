import type {
  RecentKind,
  RoomScope,
  SessionDecision,
  SessionMark,
} from '@app/generated/persistence'
import type { CoreWorkspaceCommit } from '@app/lib/workspace-intents'
import { workspaceActions } from './workspace'

type Commit = Promise<CoreWorkspaceCommit>

/** What a person says about one class or exam in the week. */
export const sessionActions = {
  mark: (key: string, mark: SessionMark): Commit =>
    workspaceActions.mutate({ kind: 'markSession', key, mark }),
  undoMark: (key: string): Commit =>
    workspaceActions.mutate({ kind: 'undoMarkSession', key }),
  /** An empty room follows the school, or the weekly room. `seen` is the
   * published room the form showed: one the school changed since is then the
   * person's to decide. */
  setRoom: (key: string, room: string, scope: RoomScope, seen?: string): Commit =>
    workspaceActions.mutate({ kind: 'setClassRoom', key, room, scope, seen }),
  /** Settles a change that waits, as it was shown (`version`). */
  decide: (review: string, version: string, decision: SessionDecision): Commit =>
    workspaceActions.mutate({ kind: 'decideSession', review, version, decision }),
}

/** The new grades and materials under the week. */
export const recentActions = {
  markSeen: (list: RecentKind, id: string): Commit =>
    workspaceActions.mutate({ kind: 'markRecentSeen', list, id }),
  markAllSeen: (): Commit => workspaceActions.mutate({ kind: 'markAllRecentSeen' }),
}
