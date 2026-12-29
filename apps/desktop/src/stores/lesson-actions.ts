import type { ClassDayDraft, LessonAnchor } from '@app/generated/persistence'
import type { CoreWorkspaceCommit } from '@app/lib/workspace-intents'
import { workspaceActions } from './workspace'

type Commit = Promise<CoreWorkspaceCommit>

/** What a person says about a course's class days and the lesson each was
 * (slotledger `3eb157`). Each resolves once Core stored it. */
export const lessonActions = {
  /** Sets which lesson the class starting at `occurrence` is. */
  record: (courseId: string, occurrence: string, sectionId: number): Commit =>
    workspaceActions.mutate({ kind: 'recordLesson', courseId, occurrence, sectionId }),
  /** Puts back the marks Core read before a change. */
  restoreMarks: (courseId: string, marks: LessonAnchor[]): Commit =>
    workspaceActions.mutate({ kind: 'setLessonMarks', courseId, marks }),
  saveDays: (courseId: string, draft: ClassDayDraft): Commit =>
    workspaceActions.mutate({ kind: 'editClassDays', courseId, draft }),
  undoDays: (courseId: string): Commit =>
    workspaceActions.mutate({ kind: 'undoClassDays', courseId }),
}
