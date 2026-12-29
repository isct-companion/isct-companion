import { useState } from 'react'
import { Button, Checkbox, Radio, Stack } from '@mantine/core'
import { useForm } from '@mantine/form'
import { useIsMutating, useMutation } from '@tanstack/react-query'
import { desktopBridge } from '@app/api/desktop-bridge'
import { deviceClient } from '@app/api/device-client'
import { confirmAction } from '@app/components/confirm'
import type { ResetScope } from '@app/generated/persistence'
import { t, type MessageKey } from '@app/i18n'
import { notify } from '@app/stores/notifications'
import { settingsActions } from '@app/stores/settings-actions'
import { workspaceActions } from '@app/stores/workspace'
import { DriveSignInRow } from './DriveSignInRow'
import { Row, SettingsGroup } from './parts'
import { RESET_ITEMS, ResetPanel, SCHOOL_CACHES, type ResetItem } from './ResetPanel'
import { useCloudSync } from './use-cloud-sync'

type Kind = ResetScope['kind']

const only = (on: boolean, item: ResetItem): ResetItem[] => (on ? [item] : [])

const RESET = ['reset']

/** Which reset's panel is open, and the one reset that may run at a time. Its
 * key finds it again after the page was left. */
function useResets() {
  const [open, setOpen] = useState<Kind>()
  const { mutate: run } = useMutation(
    {
      mutationKey: RESET,
      mutationFn: (reset: () => Promise<void>) => reset(),
      onError: (error) => notify.error(error),
    },
    deviceClient
  )
  const resetting = useIsMutating({ mutationKey: RESET }, deviceClient) > 0
  return { open, show: setOpen, close: () => setOpen(undefined), resetting, run }
}

interface ResetProps {
  resets: ReturnType<typeof useResets>
}

/**
 * Settings → General → Reset (`docs/data-ownership.md`): clear the school caches and read them
 * again, or return the device to its first-launch state. Each opens a
 * confirmation panel that lists what goes, what stays and about how much
 * space is freed; a full reset needs one more confirmation.
 */
export function ResetSettings() {
  const resets = useResets()
  return (
    <SettingsGroup title="settings.reset.group" tone="danger">
      <ClearCaches resets={resets} />
      <FullReset resets={resets} />
    </SettingsGroup>
  )
}

interface OpenButtonProps extends ResetProps {
  kind: Kind
  label: MessageKey
  onOpen: () => void
}

function OpenButton({ resets, kind, label, onOpen }: OpenButtonProps) {
  const { open, resetting } = resets
  return (
    <Button
      variant="light"
      color={kind === 'everything' ? 'danger' : undefined}
      disabled={resetting || open !== undefined}
      onClick={onOpen}
    >
      {t(resetting && open === kind ? 'settings.reset.resetting' : label)}
    </Button>
  )
}

function ClearCaches({ resets }: ResetProps) {
  const { resetting } = resets
  const form = useForm({ initialValues: { signOutWeb: false, deleteDownloads: false } })
  const { signOutWeb, deleteDownloads } = form.values
  const extras = [
    ...only(signOutWeb, 'webSession'),
    ...only(deleteDownloads, 'downloads'),
  ]

  const show = () => {
    form.reset()
    resets.show('school-caches')
  }

  const clear = async () => {
    await settingsActions.resetDevice({
      kind: 'school-caches',
      sign_out_web: signOutWeb,
      delete_downloads: deleteDownloads,
    })
    resets.close()
    notify.info(t('settings.reset.caches.done'))
  }

  // Signing out or deleting downloads goes past what a cache clear takes, so
  // it asks once more, naming them (as iOS and Android do).
  const confirm = async () => {
    const confirmed =
      !extras.length ||
      (await confirmAction(
        t('settings.reset.caches.alsoDeletes', {
          items: extras.map((item) => `• ${t(RESET_ITEMS[item])}`).join('\n'),
        }),
        t('settings.reset.caches.confirm'),
        { title: t('settings.reset.caches.title') }
      ))
    if (confirmed) resets.run(clear)
  }

  return (
    <>
      <Row
        id="clear-caches"
        group
        title="settings.reset.caches.title"
        hint={t('settings.reset.caches.hint')}
      >
        <OpenButton
          resets={resets}
          kind="school-caches"
          label="settings.reset.caches.open"
          onOpen={show}
        />
      </Row>
      {resets.open === 'school-caches' && (
        <ResetPanel
          title="settings.reset.caches.title"
          deletes={[...SCHOOL_CACHES, ...extras]}
          keeps={[
            'userData',
            'settings',
            'logins',
            'notes',
            ...only(!signOutWeb, 'webSession'),
            ...only(!deleteDownloads, 'downloads'),
          ]}
          // Signing out frees no space, so only the downloads change the estimate.
          estimate={{
            kind: 'school-caches',
            sign_out_web: false,
            delete_downloads: deleteDownloads,
          }}
          submit="settings.reset.caches.confirm"
          resetting={resetting}
          onSubmit={() => void confirm()}
          onCancel={resets.close}
        >
          <Checkbox
            {...form.getInputProps('signOutWeb', { type: 'checkbox' })}
            disabled={resetting}
            label={t('settings.reset.caches.signOut')}
            description={t('settings.reset.caches.signOutHint')}
          />
          <Checkbox
            {...form.getInputProps('deleteDownloads', { type: 'checkbox' })}
            disabled={resetting}
            label={t('settings.reset.caches.downloads')}
            description={t('settings.reset.caches.downloadsHint')}
          />
        </ResetPanel>
      )}
    </>
  )
}

function FullReset({ resets }: ResetProps) {
  const { resetting } = resets
  // The clouds that sync now; a full reset asks what happens to them.
  const { enabled, turnOnDrive, connectingDrive } = useCloudSync()
  const providers = enabled.map((item) => item.provider)
  const form = useForm({ initialValues: { acknowledged: false, after: 'restore' } })
  const { acknowledged, after } = form.values

  const show = () => {
    form.reset()
    resets.show('everything')
  }

  // A cancelled Drive sign-in leaves Drive off, and the pull goes on with the
  // other clouds.
  const restoreFromCloud = async () => {
    for (const provider of providers)
      await (provider === 'google-drive'
        ? turnOnDrive()
        : desktopBridge.setCloudSyncProvider(provider, true))
    await desktopBridge.syncCloudNow('pull')
    await workspaceActions.refreshSchool()
  }

  const reset = async () => {
    await settingsActions.resetDevice({ kind: 'everything' })
    resets.close()
    if (providers.length && after === 'restore') {
      try {
        await restoreFromCloud()
      } catch {
        notify.info(t('settings.reset.full.restoreFailed'))
        return
      }
    }
    notify.info(t('settings.reset.full.done'))
  }

  return (
    <>
      <Row
        id="full-reset"
        group
        title="settings.reset.full.title"
        hint={t('settings.reset.full.hint')}
      >
        <OpenButton
          resets={resets}
          kind="everything"
          label="settings.reset.full.open"
          onOpen={show}
        />
      </Row>
      {resetting && connectingDrive && <DriveSignInRow />}
      {resets.open === 'everything' && (
        <ResetPanel
          title="settings.reset.full.title"
          deletes={[...SCHOOL_CACHES, 'webSession', 'userData', 'settings', 'logins']}
          keeps={['courseFolder', 'cloud', 'logs']}
          estimate={{ kind: 'everything' }}
          submit="settings.reset.full.confirm"
          submitDisabled={!acknowledged}
          resetting={resetting}
          onSubmit={() => resets.run(reset)}
          onCancel={resets.close}
        >
          {providers.length > 0 && (
            <Radio.Group
              label={t('settings.reset.full.cloudQuestion')}
              {...form.getInputProps('after')}
            >
              <Stack gap="space5">
                <Radio
                  value="restore"
                  disabled={resetting}
                  label={t('settings.reset.full.restore')}
                  description={t('settings.reset.full.restoreHint')}
                />
                <Radio
                  value="new-device"
                  disabled={resetting}
                  label={t('settings.reset.full.newDevice')}
                  description={t('settings.reset.full.newDeviceHint')}
                />
              </Stack>
            </Radio.Group>
          )}
          <Checkbox
            {...form.getInputProps('acknowledged', { type: 'checkbox' })}
            disabled={resetting}
            label={t('settings.reset.full.acknowledge')}
          />
        </ResetPanel>
      )}
    </>
  )
}
