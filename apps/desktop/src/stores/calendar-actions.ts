import { scheduleQuery } from '@app/api/core-query'
import type { EditedRow } from '@app/generated/persistence'
import type { AcademicProfile, CalendarException } from '@app/lib/model'
import { workspaceActions } from './workspace'

export type CalendarDayDraft = Pick<
  CalendarException,
  'date' | 'type' | 'replacementDay' | 'label'
>

/** What a person changes in the academic calendar. Each resolves once Core
 * stored it; the caller shows a failure. */
export const calendarActions = {
  /** `editing` is the day as its editor opened on it, absent for a new one. */
  saveDay: (draft: CalendarDayDraft, editing?: EditedRow) =>
    workspaceActions.mutate({ kind: 'saveCalendarException', draft, editing }),
  removeDay: (exception: EditedRow) =>
    workspaceActions.mutate({ kind: 'deleteCalendarException', exception }),
  /** Quarter starts and class times, once Core has checked them. Core stores
   * only the fields changed from `shown`, and refuses one changed elsewhere
   * since. */
  saveProfile: async (shown: AcademicProfile, edited: AcademicProfile) => {
    const profile = await scheduleQuery({
      kind: 'validateAcademicProfile',
      profile: edited,
    })
    await workspaceActions.editAcademicProfile(shown, profile)
  },
}
