import type {
  AssignmentWorkspace,
  CreatedWorkspace,
  HandInIssues,
  HandInLimits,
  HandInView,
} from '@app/generated/persistence'
import { t } from '@app/i18n'
import { errorCode, invoke } from '@app/api/native-error'

export const findWorkspace = (assignment: string) =>
  invoke<HandInView>('assignment_workspace', { assignment })

/** The workspace folder was deleted outside the app. */
export const workspaceMissing = (error: unknown) =>
  errorCode(error) === 'workspace-folder-missing'

/**
 * Core downloads the attachments, writes `ASSIGNMENT.md` and creates the
 * folder once; attachments it could not fetch come back as `missing`.
 */
export const createWorkspace = (assignment: string) =>
  invoke<CreatedWorkspace>('create_assignment_workspace', { assignment })

export const openWorkspace = (path: string, target: 'finder' | 'vscode') =>
  invoke<void>('open_workspace', { path, target })
export const setWorkspaceSubmission = (path: string, zip: boolean, zipName: string) =>
  invoke<AssignmentWorkspace>('set_workspace_submission', {
    path,
    zip,
    zipName,
  })
const submissionMessages = () => ({
  waiting: t('failure.preparingYourLMSUpload'),
  queued: t('failure.filesSentToTheUpload'),
  failed: t('failure.theUploadAreaIsNot'),
  refused: t('failure.handInRefused'),
  tooManyFiles: t('failure.handInTooManyFiles'),
  fileTooLarge: t('failure.handInFileTooLarge'),
})

export const readHandInLimits = (assignment: string) =>
  invoke<HandInLimits>('hand_in_limits', { assignment })

/** What the folder would hand in now, as files or as one ZIP, over `limits`. */
export const checkHandIn = (assignment: string, limits: HandInLimits) =>
  invoke<HandInIssues>('check_hand_in', { assignment, limits })

/** Copies files chosen in the system dialog into `submit/`, creating the
 * folder first when there is none; null when none were chosen. */
export const pickHandInFiles = (assignment: string) =>
  invoke<CreatedWorkspace | null>('pick_hand_in_files', {
    assignment,
    title: t('handIn.chooseFiles'),
  })

/** The same for files dropped on the assignment, by their paths. */
export const dropHandInFiles = (assignment: string, files: string[]) =>
  invoke<CreatedWorkspace>('drop_hand_in_files', { assignment, files })

/** Queue these files for the assignment's official draft upload area. */
export const prepareSubmission = (path: string, assignment: string) =>
  invoke<{ workspace: AssignmentWorkspace; url: string }>(
    'prepare_workspace_submission',
    {
      path,
      assignment,
      messages: submissionMessages(),
    }
  )
export const deleteWorkspace = (path: string) =>
  invoke<void>('delete_workspace', { path })
