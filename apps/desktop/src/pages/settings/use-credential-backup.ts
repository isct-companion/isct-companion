import { keepPreviousData, useQuery } from '@tanstack/react-query'
import { desktopBridge } from '@app/api/desktop-bridge'
import { queryClient } from '@app/api/query-client'

/** Whether Drive holds this person's school logins and this device can open
 * them; no secret comes with it. Asked again on every showing, as another
 * device may have changed the password or deleted the copy, while a page
 * returned to keeps what it showed. */
export const useCredentialBackup = (enabled = true) =>
  useQuery(
    {
      queryKey: ['credentialBackup'],
      queryFn: () => desktopBridge.cloudCredentialSyncState(),
      enabled,
      staleTime: 0,
      gcTime: 0,
      placeholderData: keepPreviousData,
    },
    queryClient
  )
