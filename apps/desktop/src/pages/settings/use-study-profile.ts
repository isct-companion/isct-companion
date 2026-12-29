import { useState } from 'react'
import { t } from '@app/i18n'
import { errorText } from '@app/lib/error-text'
import type { StudyEnrollment } from '@app/lib/model'
import { useSharedRecords } from '@app/stores/shared-records'
import { workspaceActions } from '@app/stores/workspace'

export type StudyStage = StudyEnrollment['stage']

interface Profile {
  admissionYear?: number
  /** An empty `admittedTerm` takes the admission year's first quarter. */
  enrollments: (Omit<StudyEnrollment, 'admittedTerm'> & {
    admittedTerm: StudyEnrollment['admittedTerm'] | ''
  })[]
}

interface Draft extends Profile {
  /** A programme chosen before the year waits for it; every other choice saves
   * at once. `saved` is shown until the stored profile arrives. */
  step: 'needs-year' | 'saving' | 'saved'
  /** The stored profile the choice was made on. */
  base: string
}

/** The year and programme a person entered with: what is stored, or a choice
 * on its way there. */
export function useStudyProfile() {
  const { academicProfile } = useSharedRecords()
  const [draft, setDraft] = useState<Draft>()
  const [error, setError] = useState('')

  const stored: Profile = {
    admissionYear: academicProfile.admissionYear,
    enrollments: academicProfile.studyEnrollments ?? [],
  }
  const storedKey = JSON.stringify([stored.admissionYear, stored.enrollments])
  // Any stored profile newer than a saved draft's base wins, whoever wrote it.
  const settled = draft?.step === 'saved' && draft.base !== storedKey
  const current = draft && !settled ? draft : undefined
  const shown = current ?? stored
  const saving = current?.step === 'saving'
  const waiting = current?.step === 'needs-year'

  const choose = async ({ admissionYear, enrollments }: Profile) => {
    if (saving) return
    setError('')
    if (waiting && current.base !== storedKey) {
      // The profile changed on another device while a programme waited.
      setError(t('settings.studyProfile.theStudyProfileChangedElsewhere'))
      setDraft(undefined)
      return
    }
    const next = { admissionYear, enrollments, base: storedKey }
    if (!admissionYear && enrollments.some((enrollment) => !enrollment.admittedTerm)) {
      setError(t('settings.studyProfile.chooseAnAdmissionYear'))
      setDraft({ ...next, step: 'needs-year' })
      return
    }
    setDraft({ ...next, step: 'saving' })
    const submitted = enrollments
      .map((enrollment) => ({
        ...enrollment,
        admittedTerm: (enrollment.admittedTerm ||
          `${admissionYear}-1Q`) as StudyEnrollment['admittedTerm'],
      }))
      .sort((left, right) => left.admittedTerm.localeCompare(right.admittedTerm))
    try {
      await workspaceActions.setStudyProfile(admissionYear, submitted)
      setDraft({ ...next, enrollments: submitted, step: 'saved' })
    } catch (reason) {
      // The fields go back to what is stored; the alert says why.
      setError(errorText(reason))
      setDraft(undefined)
    }
  }

  const chooseYear = (admissionYear: number | undefined) =>
    void choose({ admissionYear, enrollments: shown.enrollments })

  const chooseStage = (stage: StudyStage) => {
    const { admissionYear, enrollments } = shown
    const last = enrollments.at(-1)
    if (stage === 'unknown' && !last?.admittedTerm) {
      // Clearing an unsaved programme drops the pending choice without saving.
      setError('')
      setDraft(undefined)
      return
    }
    const next = last
      ? { ...last, stage }
      : { stage, entryKind: 'unknown' as const, admittedTerm: '' as const }
    void choose({ admissionYear, enrollments: [...enrollments.slice(0, -1), next] })
  }

  return {
    admissionYear: shown.admissionYear,
    stage: shown.enrollments.at(-1)?.stage ?? 'unknown',
    saving,
    error,
    chooseYear,
    chooseStage,
  }
}
