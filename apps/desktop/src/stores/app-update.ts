import { create } from 'zustand'
import { desktopBridge, type AppUpdateStatus } from '@app/api/desktop-bridge'
import { notify } from './notifications'

interface AppUpdateState {
  status?: AppUpdateStatus
  pending: boolean
  check: () => Promise<void>
  download: (version: string) => Promise<boolean>
}

export const useAppUpdate = create<AppUpdateState>((set, get) => {
  const run = async <T>(command: () => Promise<T> | undefined) => {
    if (get().pending) return
    set({ pending: true })
    try {
      return await command()
    } catch (error) {
      notify.error(error)
    } finally {
      set({ pending: false })
    }
  }
  return {
    pending: false,
    check: async () => {
      await run(() => desktopBridge.checkAppUpdate())
    },
    download: async (version) =>
      (await run(() => desktopBridge.downloadAppUpdate(version))) ?? false,
  }
})
