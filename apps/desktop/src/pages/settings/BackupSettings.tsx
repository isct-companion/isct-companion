import type { ReactNode } from 'react'
import { Button, FileButton, Group, Switch, Text } from '@mantine/core'
import { desktopBridge } from '@app/api/desktop-bridge'
import { failureText } from '@app/api/native-error'
import { confirmAction } from '@app/components/confirm'
import type {
  CloudProvider,
  CloudProviderState,
  CloudSyncState,
} from '@app/generated/persistence'
import { t, type MessageKey } from '@app/i18n'
import { formatDay } from '@app/lib/civil-date'
import { errorText } from '@app/lib/error-text'
import { saveExportFile } from '@app/platform/save-export'
import { attempt, notify } from '@app/stores/notifications'
import { useSettings } from '@app/stores/settings'
import { workspaceActions } from '@app/stores/workspace'
import { DriveCredentialSync } from './DriveCredentialSync'
import { LinkRow, Row, SettingsGroup, SettingsHeader } from './parts'
import { useSettingsPage } from './settings-page'
import { PROVIDER_NAMES, useCloudSync } from './use-cloud-sync'

/** What a service's row says under its name; nothing while it is off. */
const providerHint = (
  { failure, enabled, lastSyncedAt }: CloudProviderState,
  automatic: boolean,
  when: (iso: string) => string
): ReactNode => {
  if (failure)
    return (
      <>
        <Text inherit c="danger">
          {t('settings.backup.couldNotUpdateThisCloud')}
        </Text>
        {/* The provider's own reason (signed out, another workspace, offline):
            without it every failure looks the same. */}
        {failureText(failure)}
        {lastSyncedAt && (
          <Text inherit>
            {t('settings.backup.lastSyncedDate', { date: when(lastSyncedAt) })}
          </Text>
        )}
      </>
    )
  if (!enabled) return undefined
  if (lastSyncedAt) return t('settings.backup.syncedDate', { date: when(lastSyncedAt) })
  return t(
    automatic ? 'settings.backup.waitingForTheFirstSync' : 'settings.backup.notAutomatic'
  )
}

const syncTitle = (sync: CloudSyncState, failed: boolean): MessageKey => {
  if (sync.syncing) return 'settings.backup.syncing'
  if (failed) return 'settings.backup.syncNeedsAttention'
  return sync.uploaded ? 'syncStatus.upToDate' : 'settings.backup.savedOnThisDevice'
}

/** Google Drive while its sign-in is open in the browser. The browser cannot
 * tell that its page was closed, so the row offers the way out. */
function DriveSignInRow() {
  const cancel = () => attempt(desktopBridge.cancelCloudSignIn())

  return (
    <Row
      id="cloud"
      group
      titleText={PROVIDER_NAMES['google-drive']}
      hint={t('settings.backup.waitingForBrowserSignIn')}
    >
      <Button variant="subtle" color="muted" onClick={cancel}>
        {t('common.cancel')}
      </Button>
    </Row>
  )
}

/**
 * Sync runs on its own (slotledger approach/cloud-upload-queue): this page only chooses the
 * services; `CloudBackups` offers the versions they keep to restore.
 */
export function BackupSettings() {
  const { locale } = useSettings()
  const { openSection } = useSettingsPage()
  const {
    sync,
    problem,
    syncAvailable,
    busy,
    run,
    connectDrive,
    connectingDrive,
    enabled,
  } = useCloudSync()

  const when = (iso: string) => formatDay(iso, locale, { time: true })
  const automatic = sync?.automatic ?? false
  // Keychain sync only helps once iCloud itself works on this device.
  const icloud = enabled.some((item) => item.provider === 'icloud' && !item.failure)
  const drive = enabled.some((item) => item.provider === 'google-drive')
  const latest = sync?.history?.[0]
  const lastSynced = enabled
    .flatMap((item) => item.lastSyncedAt ?? [])
    .sort()
    .at(-1)

  const setProvider = (provider: CloudProvider, on: boolean) => {
    if (provider === 'google-drive' && on) connectDrive()
    else run(() => desktopBridge.setCloudSyncProvider(provider, on))
  }
  const setAutomatic = (on: boolean) => run(() => desktopBridge.setCloudSyncAutomatic(on))
  const syncNow = (direction: 'upload' | 'pull') =>
    run(() => desktopBridge.syncCloudNow(direction))

  return (
    <>
      <SettingsHeader title="settings.main.backup" />
      <SettingsGroup
        title="settings.backup.sync"
        footer={syncAvailable && sync && !drive && t('settings.backup.loginsWithDrive')}
      >
        {problem && (
          <Row id="cloud" group title="settings.backup.cloudSync" hint={problem} />
        )}
        {syncAvailable && (
          <Row
            id="sync-automatic"
            title="settings.backup.syncAutomatically"
            hint={t(
              automatic
                ? 'settings.backup.pullsOtherDevicesChangesWhen'
                : 'settings.backup.uploadAndPullByHand'
            )}
          >
            <Switch
              checked={automatic}
              disabled={busy || !sync}
              onChange={(event) => setAutomatic(event.currentTarget.checked)}
            />
          </Row>
        )}
        {sync?.providers.map((item) =>
          connectingDrive && item.provider === 'google-drive' ? (
            <DriveSignInRow key={item.provider} />
          ) : (
            <Row
              key={item.provider}
              id={item.provider === 'google-drive' ? 'cloud' : 'icloud'}
              titleText={PROVIDER_NAMES[item.provider]}
              hint={providerHint(item, automatic, when)}
            >
              <Switch
                checked={item.enabled}
                disabled={busy}
                onChange={(event) =>
                  setProvider(item.provider, event.currentTarget.checked)
                }
              />
            </Row>
          )
        )}
        {sync && enabled.length > 0 && (
          <Row
            id="sync-now"
            group
            title={syncTitle(
              sync,
              enabled.some((item) => item.failure)
            )}
            hint={
              lastSynced &&
              t('settings.backup.lastSyncedDate', { date: when(lastSynced) })
            }
          >
            <Group gap="space4" wrap="nowrap">
              <Button
                variant="subtle"
                disabled={busy || sync.syncing}
                onClick={() => syncNow('upload')}
              >
                {t('settings.backup.upload')}
              </Button>
              <Button
                variant="subtle"
                disabled={busy || sync.syncing}
                onClick={() => syncNow('pull')}
              >
                {t('settings.backup.pull')}
              </Button>
            </Group>
          </Row>
        )}
      </SettingsGroup>
      {latest && (
        <SettingsGroup>
          <LinkRow
            id="cloud-backups"
            title="settings.backup.cloudBackups"
            hint={t('settings.backup.latestDate', { date: when(latest.savedAt) })}
            open={() => openSection('cloud-backups')}
          />
        </SettingsGroup>
      )}
      {(icloud || drive) && (
        <SettingsGroup title="settings.backup.loginCredentials">
          {icloud && (
            <Row
              id="credential-keychain"
              group
              title="settings.backup.icloudKeychain"
              hint={t('settings.backup.schoolLoginsSyncWithICloud')}
            />
          )}
          {drive && <DriveCredentialSync />}
        </SettingsGroup>
      )}
      <SettingsGroup>
        <BackupFile uploaded={sync?.uploaded ?? false} />
      </SettingsGroup>
    </>
  )
}

interface BackupFileProps {
  /** What this device holds is in the cloud. */
  uploaded: boolean
}

/** The workspace as a file: saved from here, or restored over what is stored. */
function BackupFile({ uploaded }: BackupFileProps) {
  const exportWorkspace = () =>
    void saveExportFile('IsctCompanion.json', workspaceActions.exportData, notify.info)

  const importFile = async (file: File | null) => {
    if (!file) return
    // A restore is the newest edit. What this device has not uploaded is in no
    // cloud backup, so restoring over it cannot be undone from the list.
    const warning = [
      t('settings.backup.restoreThisFileOnAll'),
      ...(uploaded ? [] : [t('settings.backup.restoreIsFinal')]),
    ].join(' ')
    if (!(await confirmAction(warning, t('common.restore')))) return
    try {
      await workspaceActions.importData(await file.text())
      notify.info(t('settings.backup.backupRestored'))
    } catch (error) {
      notify.info(t('settings.backup.importFailedReason', { reason: errorText(error) }))
    }
  }

  return (
    <Row id="file" group title="settings.backup.backupFile">
      <Group gap="space4" wrap="nowrap">
        <Button variant="light" onClick={exportWorkspace}>
          {t('settings.backup.export')}
        </Button>
        <FileButton
          accept="application/json,.json"
          onChange={(file) => void importFile(file)}
        >
          {(props) => (
            <Button variant="light" {...props}>
              {t('settings.backup.import')}
            </Button>
          )}
        </FileButton>
      </Group>
    </Row>
  )
}
