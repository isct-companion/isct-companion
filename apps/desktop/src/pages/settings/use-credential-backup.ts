import { useId } from 'react'
import { useQuery } from '@tanstack/react-query'
import { desktopBridge } from '@app/api/desktop-bridge'
import { deviceClient } from '@app/api/device-client'

/** Whether Drive holds this person's school logins and this device can open
 * them; no secret comes with it. Asked again on every showing, as another
 * device may have changed the password or deleted the copy. Where Drive
 * cannot be reached, what this page showed last stays. */
export const useCredentialBackup = (enabled = true) =>
  useQuery(
    {
      queryKey: ['credentialBackup', useId()],
      queryFn: () => desktopBridge.cloudCredentialSyncState(),
      enabled,
      staleTime: 0,
    },
    deviceClient
  )
