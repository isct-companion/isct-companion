import { useState } from 'react'
import { Button, Group, PasswordInput, Stack } from '@mantine/core'
import { useForm } from '@mantine/form'
import { desktopBridge } from '@app/api/desktop-bridge'
import { confirmAction } from '@app/components/confirm'
import { FormActions, Notice } from '@app/components/ui'
import {
  SavedPasswordInput,
  useSavedSecret,
} from '@app/features/school-account/saved-secret'
import {
  CREDENTIAL_PASSWORD_LENGTH,
  type CredentialBackupState,
} from '@app/generated/persistence'
import { t, type MessageKey } from '@app/i18n'
import { notify } from '@app/stores/notifications'
import { Row } from './parts'
import { useCredentialBackup } from './use-credential-backup'

const NO_PASSWORDS = { current: '', password: '', confirm: '' }

/** What the password fields are open for. */
type Mode = 'restore' | 'change' | 'set-up'
const MODES: Record<Mode, { hint: MessageKey; submit: MessageKey }> = {
  restore: {
    hint: 'settings.backup.enterThePasswordSetOn',
    submit: 'common.restore',
  },
  change: { hint: 'settings.backup.chooseANewPassword', submit: 'common.save' },
  'set-up': { hint: 'settings.backup.chooseAPassword', submit: 'settings.backup.turnOn' },
}

const modeOf = (
  state: CredentialBackupState | undefined,
  editing: boolean
): Mode | undefined => {
  if (state === 'locked') return 'restore'
  // Not known (yet): neither a first password nor a change can be asked for.
  if (!state || !editing) return undefined
  return state === 'on' ? 'change' : 'set-up'
}

const hintOf = (
  state: CredentialBackupState | undefined,
  mode: Mode | undefined
): MessageKey => {
  if (!state) return 'settings.backup.checkingGoogleDrive'
  if (mode) return MODES[mode].hint
  return state === 'on' ? 'settings.extensions.on' : 'settings.main.off'
}

const newPasswordAllowed = (password: string) => {
  const length = Array.from(password).length
  return (
    length >= CREDENTIAL_PASSWORD_LENGTH.min && length <= CREDENTIAL_PASSWORD_LENGTH.max
  )
}

/** School logins in an encrypted Drive file. Core decides what a password does
 * and keeps it only on success; this shows the state Core reads back. */
export function DriveCredentialSync() {
  /** Unknown while Drive is being checked, or when it could not be reached. */
  const { data: state, refetch } = useCredentialBackup()
  const [editing, setEditing] = useState(false)
  const saved = useSavedSecret('backup-password')
  const mode = modeOf(state, editing)
  const restoring = mode === 'restore'
  // A backup opens with whatever password made it, which earlier versions
  // allowed shorter; only a new password meets the length Core requires. What
  // is missing keeps the main button off, so no rule needs a message.
  const form = useForm({
    initialValues: NO_PASSWORDS,
    validate: {
      current: (current) => mode === 'change' && !current,
      password: (password) => (restoring ? !password : !newPasswordAllowed(password)),
      confirm: (confirm, { password }) =>
        !restoring && (!confirm || confirm !== password),
    },
  })
  const { password, confirm } = form.values
  const busy = form.submitting

  const reset = () => {
    saved.hide()
    // Not `form.reset`, which would also end the run that empties them.
    form.setValues(NO_PASSWORDS)
    setEditing(false)
  }

  /** Another device may have changed the password or deleted the copy, so the
   * state is read back after a failure too. */
  const run = async (done: MessageKey, action: () => Promise<unknown>) => {
    form.setSubmitting(true)
    try {
      await action()
      reset()
      notify.info(t(done))
    } catch (error) {
      notify.error(error)
    }
    // Where Drive cannot be reached, what is shown stays.
    const { data: next } = await refetch()
    if (next !== state) reset()
    form.setSubmitting(false)
  }

  const save = ({ current, password }: typeof NO_PASSWORDS) =>
    mode === 'change'
      ? run('settings.backup.passwordChanged', () =>
          desktopBridge.changeCloudCredentialSyncPassword(current, password)
        )
      : run('settings.backup.loginCredentialsHaveBeenSynced', () =>
          desktopBridge.enableCloudCredentialSync(password)
        )

  const turnOff = async () => {
    const confirmed = await confirmAction(
      t('settings.backup.turnOffCredentialSyncConfirm'),
      t('settings.backup.turnOff')
    )
    // Only this device's key is removed; the Drive file stays unlockable.
    if (confirmed)
      await run('settings.backup.loginCredentialSyncIsDisabled', () =>
        desktopBridge.clearCloudCredentialSyncPassword()
      )
  }

  const remove = async () => {
    const confirmed = await confirmAction(
      t('settings.backup.deleteCredentialsConfirm'),
      t('common.delete')
    )
    if (confirmed)
      await run('settings.backup.loginCredentialsAreDeleted', () =>
        desktopBridge.deleteCloudCredentialSync()
      )
  }

  const deleteButton = (
    <Button variant="subtle" color="danger" disabled={busy} onClick={() => void remove()}>
      {t('common.delete')}
    </Button>
  )

  return (
    <>
      <Row
        id="credential-sync"
        group
        title={
          restoring
            ? 'settings.backup.restoreLoginCredentials'
            : 'settings.backup.loginCredentialSync'
        }
        hint={t(hintOf(state, mode), CREDENTIAL_PASSWORD_LENGTH)}
      >
        {/* A form, so Enter in a password field saves. */}
        <form onSubmit={form.onSubmit(save)}>
          <Stack gap="space4" w={mode && 280}>
            {mode === 'change' && (
              <PasswordInput
                {...form.getInputProps('current')}
                autoComplete="current-password"
                placeholder={t('settings.backup.currentPassword')}
                aria-label={t('settings.backup.currentPassword')}
                disabled={busy}
              />
            )}
            {mode && (
              <PasswordInput
                {...form.getInputProps('password')}
                minLength={restoring ? undefined : CREDENTIAL_PASSWORD_LENGTH.min}
                autoComplete={restoring ? 'current-password' : 'new-password'}
                placeholder={t(
                  restoring
                    ? 'settings.backup.encryptionPassword'
                    : 'settings.backup.newPassword'
                )}
                aria-label={t('settings.backup.credentialEncryptionPassword')}
                disabled={busy}
              />
            )}
            {mode && !restoring && (
              <PasswordInput
                {...form.getInputProps('confirm')}
                error={
                  confirm &&
                  confirm !== password &&
                  t('settings.backup.theTwoPasswordsDoNot')
                }
                minLength={CREDENTIAL_PASSWORD_LENGTH.min}
                autoComplete="new-password"
                placeholder={t('settings.backup.confirmPassword')}
                aria-label={t('settings.backup.confirmCredentialEncryptionPassword')}
                disabled={busy}
              />
            )}
            {mode && (
              <FormActions
                busy={busy}
                // A forgotten password is a reason to delete.
                start={restoring && deleteButton}
                onCancel={restoring ? undefined : reset}
                submit={t(MODES[mode].submit)}
                submitProps={{ disabled: !form.isValid() }}
              />
            )}
            {!mode && state === 'off' && (
              <Button variant="light" disabled={busy} onClick={() => setEditing(true)}>
                {t('settings.backup.setUp')}
              </Button>
            )}
            {!mode && state === 'on' && (
              <Group justify="flex-end" gap="space4">
                <Button variant="subtle" disabled={busy} onClick={() => setEditing(true)}>
                  {t('settings.backup.changePassword')}
                </Button>
                <Button variant="subtle" disabled={busy} onClick={() => void turnOff()}>
                  {t('settings.backup.turnOff')}
                </Button>
                {deleteButton}
              </Group>
            )}
          </Stack>
        </form>
      </Row>
      {!mode && state === 'on' && (
        <Row
          id="credential-sync-password"
          group
          title="settings.backup.encryptionPassword"
        >
          <SavedPasswordInput
            readOnly
            saved={saved}
            kept
            value=""
            autoComplete="off"
            aria-label={t('settings.backup.encryptionPassword')}
          />
        </Row>
      )}
      {mode && (
        <Notice tone="warn" mt="space5" role="note">
          {t('settings.backup.encryptedWithThisPasswordBefore')}
        </Notice>
      )}
    </>
  )
}
