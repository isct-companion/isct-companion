import { desktopBridge } from '@app/api/desktop-bridge'
import { errorCode } from '@app/api/native-error'
import type {
  ExamAction,
  ExamAnswer,
  ExamReportReason,
  ExamRequestDraft,
  ExamSchedule,
  ExamUploadDraft,
  ExamUploadEdit,
  ExamUploadFile,
  ExamUploadForm,
  ExamUploadStart,
  ExamView,
} from '@app/generated/persistence'
import type { CoreWorkspaceCommit } from '@app/lib/workspace-intents'
import { attempt, notify } from './notifications'
import { workspaceActions } from './workspace'

type Commit = Promise<CoreWorkspaceCommit>

/** Core takes an empty field as one left out. */
const scheduleFields = ({ date, startTime, endTime, room }: ExamSchedule) => ({
  date: date || undefined,
  startTime: startTime || undefined,
  endTime: endTime || undefined,
  room: room || undefined,
})

/** What a person does to the exams on their schedule. Each resolves once Core
 * stored it; the caller shows a failure. */
export const examActions = {
  /** With `ifChanged`, only when the values differ from what the exam shows:
   * an unchanged form saved for another reason would otherwise settle a
   * published-timetable conflict as "keep mine". */
  edit: (examKey: string, schedule: ExamSchedule, ifChanged?: true): Commit =>
    workspaceActions.mutate({
      kind: 'editExam',
      examKey,
      ...scheduleFields(schedule),
      ifChanged,
    }),
  /** Every field follows the published exam again. */
  resetToPublished: (examKey: string): Commit =>
    workspaceActions.mutate({ kind: 'editExam', examKey }),
  link: (examKey: string, courseId: string | undefined): Commit =>
    workspaceActions.mutate({ kind: 'linkExam', examKey, courseId }),
  remove: (examKey: string): Commit =>
    workspaceActions.mutate({ kind: 'removeExam', examKey }),
  /** Puts back what `remove` changed: a published exam's course link, or a
   * session's mark with its own date, times and room. */
  undoRemove: ({ origin, key, courseId }: ExamView): Commit =>
    workspaceActions.mutate(
      origin === 'published'
        ? { kind: 'linkExam', examKey: key, courseId: courseId ?? undefined }
        : { kind: 'undoMarkSession', key }
    ),
}

type AnswerKind = ExamAnswer['kind']
type AnswerOf<K extends AnswerKind> = Extract<ExamAnswer, { kind: K }>
type ValueKind = Exclude<AnswerKind, 'done'>

const isAnswerOf = <K extends AnswerKind>(
  answer: ExamAnswer,
  kinds: readonly K[]
): answer is AnswerOf<K> => (kinds as readonly AnswerKind[]).includes(answer.kind)

let callsRunning = 0
/** Whether ScienceTokyoExam still owes an answer. */
export const examShareBusy = () => callsRunning > 0

/** Core's answer from ScienceTokyoExam. A failure rejects, and is shown
 * unless the caller says it in place (`quiet`) or the person cancelled; a lost
 * session reaches the page as an `exam-account` event. */
export async function askExamShare<K extends AnswerKind>(
  action: ExamAction,
  kinds: readonly K[],
  { quiet = false } = {}
): Promise<AnswerOf<K>> {
  callsRunning += 1
  try {
    const answer = await desktopBridge.examShare(action)
    if (!isAnswerOf(answer, kinds)) throw new Error(`No answer to ${action.kind}.`)
    return answer
  } catch (error) {
    if (!quiet && errorCode(error) !== 'cancelled') notify.error(error)
    throw error
  } finally {
    callsRunning -= 1
  }
}

/** The same for a press, whose failure needs no more than being shown. */
const press = <K extends AnswerKind>(action: ExamAction, ...kinds: K[]) =>
  askExamShare(action, kinds).catch(() => undefined)
const pressFor = async <K extends ValueKind>(action: ExamAction, kind: K) => {
  const answer: AnswerOf<ValueKind> | undefined = await press(action, kind)
  return answer?.value as AnswerOf<K>['value'] | undefined
}

const openDocument = (id: string) =>
  pressFor({ kind: 'open', id, download: false }, 'document')

export type ExamAccountAction = Extract<
  ExamAction['kind'],
  'connect' | 'acceptTerms' | 'decline' | 'disconnect' | 'deleteAccount'
>

/** What a person does on ScienceTokyoExam. Each shows its own failure and then
 * answers undefined (or false). */
export const pastExamActions = {
  readAccount: () => pressFor({ kind: 'account' }, 'account'),
  changeAccount: (kind: ExamAccountAction) => pressFor({ kind }, 'account'),
  cancelConnect: () => desktopBridge.examShare({ kind: 'cancelConnect' }),

  /** The choices a form offers, asked for each time one opens: Core reads them
   * from the service and keeps them for five minutes. */
  formChoices: () => pressFor({ kind: 'choices' }, 'choices'),
  findSubjects: (query: string) => pressFor({ kind: 'search', query }, 'subjects'),

  /** Opens a document in the system's own application. */
  open: async (id: string) => {
    const file = await openDocument(id)
    if (file) attempt(desktopBridge.examOpenFile(id, file.path))
  },
  /** Keeps a document for offline use, then saves a copy to Downloads. */
  download: async (id: string) => {
    const file = await openDocument(id)
    if (!file) return
    try {
      if (!file.downloaded && !file.offline)
        await desktopBridge.examRetainFile(id, file.path)
      return await desktopBridge.examSaveCopy(id, file.path)
    } catch (error) {
      notify.error(error)
    }
  },
  /** Answers whether the document is saved now. */
  setSaved: (id: string, saved: boolean) =>
    pressFor({ kind: 'save', id, saved }, 'saved'),
  report: async (id: string, reason: ExamReportReason, detail: string) =>
    Boolean(await press({ kind: 'report', id, reason, detail }, 'done')),
  /** Both answer the library as it is now. */
  removeDownload: (id: string) => pressFor({ kind: 'removeDownload', id }, 'library'),
  deleteSubmission: (id: string) => pressFor({ kind: 'deleteSubmission', id }, 'library'),

  createRequest: async (draft: ExamRequestDraft) =>
    Boolean(await press({ kind: 'createRequest', draft }, 'done')),
  /** Both answer the first page of the list on screen (`mine`). */
  setRequestOpen: (id: string, open: boolean, mine: boolean) =>
    pressFor({ kind: 'setRequestOpen', id, open, mine }, 'requests'),
  deleteRequest: (id: string, mine: boolean) =>
    pressFor({ kind: 'deleteRequest', id, mine }, 'requests'),

  startUpload: (start: ExamUploadStart) =>
    pressFor({ kind: 'uploadForm', start }, 'uploadForm'),
  /** Core applies the edits that follow a rule and answers the whole form. */
  editUpload: (form: ExamUploadForm, edit: ExamUploadEdit) =>
    pressFor({ kind: 'editUpload', form, edit }, 'uploadForm'),
  upload: (files: ExamUploadFile[], draft: ExamUploadDraft) =>
    press({ kind: 'upload', files, draft }, 'uploaded', 'done'),
  recoverUpload: () => press({ kind: 'recoverUpload' }, 'uploaded', 'done'),
  cancelUpload: () => desktopBridge.examShare({ kind: 'cancelUpload' }),
}
