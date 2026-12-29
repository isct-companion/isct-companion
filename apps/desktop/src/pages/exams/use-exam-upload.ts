import { useState } from 'react'
import { desktopBridge } from '@app/api/desktop-bridge'
import type {
  ExamChoices,
  ExamUploadDraft,
  ExamUploadFile,
  ExamUploadForm,
  ExamUploadStart,
} from '@app/generated/persistence'
import { t } from '@app/i18n'
import { pastExamActions } from '@app/stores/exam-actions'
import { notify } from '@app/stores/notifications'
import { readExamsAgain } from './exam-queries'

/** Sharing a past exam: the form while its dialog is open, and the upload
 * under way. `openDocument` shows the new document. */
export function useExamUpload(openDocument: (id: string) => Promise<void>) {
  const [dialog, setDialog] = useState<{ form: ExamUploadForm; choices: ExamChoices }>()
  const [running, setRunning] = useState(false)

  const close = () => {
    setDialog(undefined)
    void desktopBridge.examUploadClearFiles().catch(() => undefined)
  }
  const start = async (from: ExamUploadStart) => {
    // One after the other, so a failure is told once.
    const choices = await pastExamActions.formChoices()
    if (!choices) return
    const form = await pastExamActions.startUpload(from)
    if (form) setDialog({ form, choices })
  }
  const finish = async (upload: ReturnType<typeof pastExamActions.upload>) => {
    setRunning(true)
    const answer = await upload
    setRunning(false)
    if (!answer) return
    // The upload changed what every view lists.
    readExamsAgain()
    if (answer.kind === 'done') {
      notify.info(t('examShare.upload.cleaned'))
      return
    }
    close()
    notify.info(t('examShare.upload.uploaded'))
    // Core names the new document when it can.
    if (answer.value) void openDocument(answer.value)
  }

  return {
    dialog,
    running,
    start: (from: ExamUploadStart) => void start(from),
    send: (files: ExamUploadFile[], draft: ExamUploadDraft) =>
      void finish(pastExamActions.upload(files, draft)),
    recover: () => void finish(pastExamActions.recoverUpload()),
    close,
  }
}
