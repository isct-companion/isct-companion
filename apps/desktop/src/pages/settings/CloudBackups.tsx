import { useState } from 'react'
import { Button } from '@mantine/core'
import { desktopBridge } from '@app/api/desktop-bridge'
import { chooseAction, confirmAction } from '@app/components/confirm'
import type { CloudHistoryEntry } from '@app/generated/persistence'
import { t } from '@app/i18n'
import { formatDay } from '@app/lib/civil-date'
import { notify } from '@app/stores/notifications'
import { useSettings } from '@app/stores/settings'
import { workspaceActions } from '@app/stores/workspace'
import { Row, SettingsGroup, SettingsHeader } from './parts'
import { RestoreDiff } from './RestoreDiff'
import { useSettingsPage } from './settings-page'
import { PROVIDER_NAMES, useCloudSync } from './use-cloud-sync'

/** Core lists each restorable version once across all clouds, newest first. */
export function CloudBackups() {
  const { locale } = useSettings()
  const { openSection } = useSettingsPage()
  const { sync, busy, run } = useCloudSync()
  /** The version being compared with this device. */
  const [comparing, setComparing] = useState<string>()

  const versions = (sync?.history ?? []).map((version) => ({
    version,
    savedAt: formatDay(version.savedAt, locale, { time: true }),
    source: [
      version.device,
      version.providers.map((provider) => PROVIDER_NAMES[provider]).join(' / '),
    ].join(' · '),
  }))

  const compare = async (id: string) => {
    setComparing(id)
    try {
      return await desktopBridge.previewCloudRestore(id)
    } finally {
      setComparing(undefined)
    }
  }

  const restore = ({ id }: CloudHistoryEntry, savedAt: string) =>
    run(async () => {
      const preview = await compare(id)
      const title = t('restorePreview.title', { date: savedAt })
      if (!preview.changes.sections.length) {
        await chooseAction(
          t('restorePreview.same'),
          [{ id: 'close', label: t('restorePreview.close') }],
          { title }
        )
        return
      }
      const confirmed = await confirmAction(
        <RestoreDiff preview={preview} />,
        t('common.restore'),
        { title }
      )
      if (!confirmed) return
      const next = await desktopBridge.restoreCloudVersion(id)
      await workspaceActions.refreshSchool()
      notify.info(t('settings.backup.restoredTheEarlierVersion'))
      return next
    })

  return (
    <>
      <SettingsHeader
        title="settings.backup.cloudBackups"
        back={{ title: 'settings.main.backup', open: () => openSection('backup') }}
      />
      <SettingsGroup footer={t('settings.backup.historyRetention')}>
        {versions.map(({ version, savedAt, source }) => (
          <Row key={version.id} group titleText={savedAt} hint={source}>
            <Button
              variant="light"
              disabled={busy || sync?.syncing}
              onClick={() => restore(version, savedAt)}
            >
              {t(
                comparing === version.id ? 'restorePreview.comparing' : 'common.restore'
              )}
            </Button>
          </Row>
        ))}
      </SettingsGroup>
    </>
  )
}
