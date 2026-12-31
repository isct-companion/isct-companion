import { useId, useLayoutEffect } from 'react'
import { create } from 'zustand'
import { desktopBridge } from '@app/api/desktop-bridge'
import { useWindowActive } from '@app/hooks/use-window-active'

interface ModalState {
  /** The app's open dialogs, the one on top last. */
  app: string[]
  native: number
  held: number
}

const useModals = create<ModalState>(() => ({ app: [], native: 0, held: 0 }))

export const useAppModalOpen = () => useModals(({ app }) => app.length > 0)

/** True while any app modal, native school dialog, or unfocused window blocks
 * automatic dialogs and notice countdowns. */
export function useSurfaceBlocked() {
  const modal = useModals(({ app, native }) => app.length > 0 || native > 0)
  const active = useWindowActive()
  return modal || !active
}

/** True while a form the person is filling in, such as signing in, asks
 * automatic dialogs (the update prompt, notices) to wait. */
export const useAutomaticDialogsHeld = () => useModals(({ held }) => held > 0)

/** Holds automatic dialogs while the calling form is shown. */
export function useHoldAutomaticDialogs(open = true) {
  useLayoutEffect(() => {
    if (!open) return
    useModals.setState(({ held }) => ({ held: held + 1 }))
    return () => useModals.setState(({ held }) => ({ held: held - 1 }))
  }, [open])
}

/** Lists the calling dialog while it is open; answers whether it is on top. */
export function useAppModalLayer(open: boolean) {
  const id = useId()
  useLayoutEffect(() => {
    if (!open) return
    useModals.setState(({ app }) => ({ app: [...app, id] }))
    return () =>
      useModals.setState(({ app }) => ({ app: app.filter((other) => other !== id) }))
  }, [id, open])
  return useModals(({ app }) => app.at(-1) === id)
}

export const trackNativeModals = () => {
  const stop = desktopBridge.onSchoolNativeModal((opened) => {
    useModals.setState((state) => ({
      native: Math.max(0, state.native + (opened ? 1 : -1)),
    }))
  })
  return () => {
    stop()
    useModals.setState({ native: 0 })
  }
}
