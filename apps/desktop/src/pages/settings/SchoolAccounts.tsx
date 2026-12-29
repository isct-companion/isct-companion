import { useEffect, useState } from 'react'
import { Stack } from '@mantine/core'
import { desktopBridge, nativeOs } from '@app/api/desktop-bridge'
import { schoolSessions } from '@app/api/school-session'
import { SyncPrompt } from '@app/features/guide/guide'
import type {
  CredentialSummary,
  SchoolCredentialStatus,
} from '@app/generated/persistence'
import { t } from '@app/i18n'
import { notify } from '@app/stores/notifications'
import { SettingsHeader } from './parts'
import { SchoolAccount } from './SchoolAccount'
import { useSettingsPage } from './settings-page'
import { useCredentialBackup } from './use-credential-backup'

const NOTHING_SAVED: CredentialSummary = {
  availability: 'not-configured',
  saved: false,
  username: '',
  hasOtp: false,
  hasMatrix: false,
}

export function SchoolAccounts() {
  const { openSection } = useSettingsPage()
  // Whether saved logins still have no way to another device. iCloud Keychain
  // takes them from a Mac on its own. Without Drive the read fails, and there
  // is no way either.
  const backup = useCredentialBackup(nativeOs() === 'windows')
  const unsynced = !backup.isPending && backup.data !== 'on'
  // It names the school IDs, so it stays out of the query cache.
  const [status, setStatus] = useState<SchoolCredentialStatus>()
  const saved = Boolean(status?.science.saved || status?.tokyoTech.saved)

  const refresh = async () => setStatus(await desktopBridge.schoolCredentialStatus())
  const openSync = () => openSection('backup')

  useEffect(() => {
    const read = () => void refresh().catch(notify.error)
    read()
    return schoolSessions.subscribe(read)
  }, [])

  return (
    <>
      <SettingsHeader title="settings.main.schoolAccounts" />
      <Stack gap="space8">
        {/* Before the fields, so nobody types what sync would have brought. */}
        {status && !saved && <SyncPrompt onClick={openSync} />}
        <SchoolAccount
          profile="science"
          title={t('web.site.sciencePortal')}
          summary={status?.science ?? NOTHING_SAVED}
          refresh={refresh}
        />
        <SchoolAccount
          profile="tokyo-tech"
          title={t('webRouter.tokyoTechPortal')}
          summary={status?.tokyoTech ?? NOTHING_SAVED}
          refresh={refresh}
        />
        {saved && unsynced && <SyncPrompt saved onClick={openSync} />}
      </Stack>
    </>
  )
}
