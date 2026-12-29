import { useState } from 'react'
import { useForm } from '@mantine/form'
import { useListState } from '@mantine/hooks'
import { desktopBridge } from '@app/api/desktop-bridge'
import type {
  ExamUploadDraft,
  ExamUploadEdit,
  ExamUploadFile,
  ExamUploadForm,
} from '@app/generated/persistence'
import { t } from '@app/i18n'
import { errorText } from '@app/lib/error-text'
import { pastExamActions } from '@app/stores/exam-actions'
import { useUploadReadiness } from './exam-queries'

export type UploadForm = ReturnType<typeof useUploadForm>

/** The upload dialog's files and form. Core applies the edits that follow a
 * rule (subjects, role) and checks the files; the service checks the rest when
 * it is sent. */
export function useUploadForm(initial: ExamUploadForm) {
  // Apart from the form, which copies its values on every change: Core is
  // asked about the files only when this list itself changes.
  const [files, fileList] = useListState<ExamUploadFile>()
  // A Core edit answers new values; what went wrong with the files stays.
  const form = useForm({ initialValues: initial, clearInputErrorOnChange: false })
  const [choosing, setChoosing] = useState(false)
  /** Core is asked about a subject or a role. */
  const [asking, setAsking] = useState(false)
  const readiness = useUploadReadiness(files, !choosing)

  const update = (change: Partial<ExamUploadDraft>) =>
    form.setFieldValue('draft', (previous) => ({ ...previous, ...change }))
  /** Resolves whether Core took the edit. */
  const edit = async (change: ExamUploadEdit) => {
    setAsking(true)
    const next = await pastExamActions.editUpload(form.getValues(), change)
    setAsking(false)
    if (next) form.setValues(next)
    return Boolean(next)
  }
  /** The subjects found that the form does not list yet. */
  const findSubjects = async (query: string) => {
    setAsking(true)
    const found = await pastExamActions.findSubjects(query)
    setAsking(false)
    const listed = form.getValues().draft.subjectCodes
    return found?.filter(({ code }) => !listed.includes(code))
  }
  const chooseFiles = async () => {
    setChoosing(true)
    form.clearFieldError('files')
    try {
      const picked = await desktopBridge.examUploadPickFiles(
        t('examShare.upload.chooseFiles')
      )
      // Each pick adds pages after the ones already chosen; a file picked
      // again keeps its place.
      if (picked)
        fileList.setState((previous) => [
          ...previous,
          ...picked.filter((file) => !previous.some(({ path }) => path === file.path)),
        ])
    } catch (failure) {
      form.setFieldError('files', errorText(failure))
    } finally {
      setChoosing(false)
    }
  }

  return {
    form,
    files,
    fileList,
    readiness,
    choosing,
    asking,
    update,
    edit,
    findSubjects,
    chooseFiles,
  }
}
