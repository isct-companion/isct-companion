import { useMutation } from '@tanstack/react-query'
import { useEffect, useState } from 'react'
import { desktopBridge } from '@app/api/desktop-bridge'
import { deviceClient } from '@app/api/device-client'
import type { CloudProvider, CloudSyncState } from '@app/generated/persistence'
import { t } from '@app/i18n'
import { errorText } from '@app/lib/error-text'
import { notify } from '@app/stores/notifications'
import { useSettingsPage } from './settings-page'

export const PROVIDER_NAMES: Record<CloudProvider, string> = {
  icloud: 'iCloud',
  'google-drive': 'Google Drive',
}

/** Core's sync state and the one way the sync pages run an action on it. */
export function useCloudSync() {
  const { caps } = useSettingsPage()
  const [sync, setSync] = useState<CloudSyncState | null>(null)
  const [syncError, setSyncError] = useState<string>()
  const { support, reason } = caps['cloud-sync']
  const syncAvailable = support === 'supported'

  useEffect(() => {
    if (!syncAvailable) return
    return desktopBridge.onCloudSyncState(
      (state) => {
        setSync(state)
        setSyncError(undefined)
      },
      (error) => setSyncError(errorText(error))
    )
  }, [syncAvailable])

  // A failed action shows as a toast: the button may be a scroll away from the
  // top of the page. What stays wrong shows in the provider's row.
  const { mutate: run, isPending: busy } = useMutation(
    {
      mutationFn: (action: () => Promise<CloudSyncState | undefined>) => action(),
      onSuccess: (next) => {
        if (next) setSync(next)
      },
      onError: (error) => notify.error(error),
    },
    deviceClient
  )

  return {
    sync,
    /** Why there is no sync to show, when there is none. */
    problem: syncAvailable ? syncError : t(reason),
    syncAvailable,
    busy,
    run,
    enabled: (sync?.providers ?? []).filter((item) => item.enabled),
  }
}
