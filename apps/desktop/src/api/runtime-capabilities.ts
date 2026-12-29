import { useQuery } from '@tanstack/react-query'
import { desktopBridge } from './desktop-bridge'
import { deviceClient } from './device-client'

/** What this build and system can do, as the native side reports it. */
export function useRuntimeCapabilities() {
  const { data, isFetched } = useQuery(
    {
      queryKey: ['runtime-capabilities'],
      queryFn: () => desktopBridge.getRuntimeCapabilities(),
    },
    deviceClient
  )
  return { native: data, ready: isFetched }
}

/** Whether a school page can show inside the app. */
export const useSchoolWebAvailable = () =>
  useRuntimeCapabilities().native?.schoolWeb === true
