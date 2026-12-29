import { useEffect, useState } from 'react'
import { useForm } from '@mantine/form'
import { desktopBridge } from '@app/api/desktop-bridge'
import { errorCode } from '@app/api/native-error'
import { useSchoolSession } from '@app/api/school-session'
import { confirmAction } from '@app/components/confirm'
import { useSavedSecret } from '@app/features/school-account/saved-secret'
import type {
  CredentialSummary,
  SchoolAuthProfile,
  SchoolConnectOutcome,
  SchoolCredentials,
} from '@app/generated/persistence'
import { t } from '@app/i18n'
import { errorText } from '@app/lib/error-text'
import { MATRIX_SIZE } from '@app/platform/matrix-ocr'
import { notify } from '@app/stores/notifications'

interface Draft {
  username: string
  password: string
  otpSecret: string
  matrix: string[]
}

const emptyMatrix = () => Array.from({ length: MATRIX_SIZE }, () => '')
const emptyDraft = (): Draft => ({
  username: '',
  password: '',
  otpSecret: '',
  matrix: emptyMatrix(),
})

export interface SchoolAccountProps {
  profile: SchoolAuthProfile
  title: string
  summary: CredentialSummary
  /** Reads what is saved again. */
  refresh: () => Promise<void>
}

/** One school login: what is typed over what is saved, connecting with it and
 * forgetting it. */
export function useSchoolAccount({
  profile,
  title,
  summary,
  refresh,
}: SchoolAccountProps) {
  // Core's session read model; nothing while the first snapshot is out.
  const session = useSchoolSession(desktopBridge, profile)
  const savedPassword = useSavedSecret(
    profile === 'science' ? 'science-password' : 'tokyo-tech-password'
  )
  const savedMatrix = useSavedSecret('matrix')
  // The last Connect's outcome, until the next edit or Connect.
  const [outcome, setOutcome] = useState<SchoolConnectOutcome | null>(null)
  const [replacingMatrix, setReplacingMatrix] = useState(false)
  const [scanning, setScanning] = useState(false)
  // Its `root` error is a save that could not run at all (the vault, the
  // command); the session snapshot says nothing about it. An edit leaves it.
  // The secrets are never its initial values, so emptying the form keeps none.
  const form = useForm<Draft, SchoolCredentials>({
    initialValues: emptyDraft(),
    clearInputErrorOnChange: false,
    validate: {
      matrix: (cells) => {
        if (profile !== 'tokyo-tech') return null
        const count = cells.filter(Boolean).length
        const incomplete = count === 0 ? replacingMatrix : count < MATRIX_SIZE
        return incomplete && t('settings.schoolAccounts.fillAll70MatrixCells')
      },
    },
    transformValues: ({ matrix, ...values }) => ({ ...values, matrix: matrix.join('') }),
  })
  const { values: draft, submitting: busy, setValues } = form

  // Signed in, Connect only has something to do once an entry changed.
  const changed =
    Boolean(draft.password || draft.otpSecret) ||
    draft.matrix.some(Boolean) ||
    draft.username.trim() !== summary.username
  const offersConnect = busy || !summary.saved || changed
  const canConnect = offersConnect && !busy && !scanning && !session?.signOutPending

  // Each status read fills in the saved ID where the field is empty.
  useEffect(
    () => setValues((current) => ({ username: current.username || summary.username })),
    [setValues, summary]
  )

  const edit = (next: Partial<Draft>) => {
    setOutcome(null)
    if (next.matrix) form.clearFieldError('matrix')
    setValues(next)
  }

  /** Empties the form and hides what was shown. Not `form.reset`, which would
   * also end the busy state too early. */
  const clear = (username = '') => {
    setValues({ ...emptyDraft(), username })
    setReplacingMatrix(false)
    savedPassword.hide()
    savedMatrix.hide()
  }

  const replaceMatrix = () => {
    setReplacingMatrix(true)
    savedMatrix.hide()
  }
  const keepSavedMatrix = () => {
    setReplacingMatrix(false)
    edit({ matrix: emptyMatrix() })
  }

  const connect = async (credentials: SchoolCredentials) => {
    if (!canConnect) return
    setOutcome(null)
    try {
      const next = await desktopBridge.connectSchool(profile, credentials)
      // Only a connection saved the draft. Any other outcome keeps it, so
      // the person can correct it (or add the OTP setup) and connect again.
      if (next.kind === 'connected') clear(credentials.username.trim())
      // The card follows Core's session; the form says what this click did.
      setOutcome(next)
      await refresh()
    } catch (reason) {
      form.setFieldError('root', errorText(reason))
      await refresh().catch(() => undefined)
    }
  }

  const signOut = async () => {
    form.setSubmitting(true)
    try {
      await desktopBridge.deleteSchoolCredentials(profile)
      setOutcome(null)
      clear()
      form.clearFieldError('root')
      await refresh()
      notify.info(t('settings.schoolAccounts.accountForgotten', { account: title }))
    } catch (reason) {
      // Signing out did not finish: Core marks the account, and its row
      // says so and offers to forget again (every step is redone). Any
      // other failure shows here.
      if (errorCode(reason) !== 'sign-out-incomplete')
        form.setFieldError('root', errorText(reason))
      await refresh().catch(() => undefined)
    } finally {
      form.setSubmitting(false)
    }
  }

  const forget = async () => {
    const confirmed = await confirmAction(
      t('settings.schoolAccounts.forgetSavedTitleCredentialsOn', { title }),
      t('settings.schoolAccounts.forget')
    )
    if (confirmed) await signOut()
  }

  return {
    session,
    form,
    draft,
    edit,
    savedPassword,
    savedMatrix,
    replacingMatrix,
    replaceMatrix,
    keepSavedMatrix,
    outcome,
    busy,
    scanning,
    setScanning,
    offersConnect,
    canConnect,
    connect,
    forget,
    /** Finishes a sign-out the person already chose, so it asks nothing. */
    finishSignOut: signOut,
  }
}
