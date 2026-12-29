import type {
  Course,
  InstructionLanguage,
  IntensiveSchedule,
  Meeting,
} from '@app/lib/model'
import { editedRow, type CoreWorkspaceCommit } from '@app/lib/workspace-intents'
import { workspaceActions } from './workspace'

type Commit = Promise<CoreWorkspaceCommit>

/** What the course form saves. Core refuses what the school sets, so a course
 * the person did not make leaves out the optional fields but `onTimetable`. */
export interface CourseDraft {
  title: string
  instructor: string
  color: string
  onTimetable?: boolean
  code?: string
  credits?: number
  instructionLanguage?: InstructionLanguage
  url?: string
  meetings?: Meeting[]
}

export type IntensiveDraft = Pick<IntensiveSchedule, 'from' | 'to' | 'periods' | 'days'>

/** What a person does to the courses on their timetable, and to its quarters.
 * Each resolves once Core stored it; the caller shows a failure (`attempt`). */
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
  /** Saves the form over `edited`, or as a new course of the quarter. */
  save: (draft: CourseDraft, termId: string, edited?: Course): Commit =>
    workspaceActions.mutate({
      kind: 'saveCourse',
      draft,
      termId: edited?.termId ?? termId,
      editing: edited && editedRow(edited),
    }),
  /** Deletes a course the person made. */
  delete: (course: Course): Commit =>
    workspaceActions.mutate({ kind: 'deleteCourseBatch', courses: [editedRow(course)] }),
  /** `edited` is the schedule as the editor opened on it, if any. */
  saveIntensiveDates: (
    courseId: string,
    draft: IntensiveDraft,
    edited?: IntensiveSchedule
  ): Commit =>
    workspaceActions.mutate({
      kind: 'saveIntensiveSchedule',
      courseId,
      draft,
      editing: edited && editedRow(edited),
    }),
  selectTerm: (termId: string): Commit =>
    workspaceActions.mutate({ kind: 'selectTerm', termId }),
  addTerm: (termId: string): Commit =>
    workspaceActions.mutate({ kind: 'addTerm', termId }),
  removeTerm: (termId: string): Commit =>
    workspaceActions.mutate({ kind: 'removeTerm', termId }),
}
