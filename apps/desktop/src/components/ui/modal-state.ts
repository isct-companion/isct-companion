import { useLayoutEffect } from 'react'
import { create } from 'zustand'
import { desktopBridge } from '@app/api/desktop-bridge'
import { useWindowActive } from '@app/hooks/use-window-active'

const useModals = create(() => ({ app: 0, native: 0, held: 0 }))

export const useAppModalOpen = () => useModals(({ app }) => app > 0)

/** True while any app modal, native school dialog, or unfocused window blocks
 * automatic dialogs and notice countdowns. */
export function useSurfaceBlocked() {
  const modal = useModals(({ app, native }) => app > 0 || native > 0)
  const active = useWindowActive()
  return modal || !active
}

/** True while a form the person is filling in, such as signing in, asks
 * automatic dialogs (the update prompt, notices) to wait. */
export const useAutomaticDialogsHeld = () => useModals(({ held }) => held > 0)

/** Counts the calling component in `layer` while `open`. */
function useLayerCount(layer: 'app' | 'held', open: boolean) {
  useLayoutEffect(() => {
    if (!open) return
    useModals.setState((state) => ({ [layer]: state[layer] + 1 }))
    return () => useModals.setState((state) => ({ [layer]: state[layer] - 1 }))
  }, [layer, open])
}

/** Holds automatic dialogs while the calling form is shown. */
export function useHoldAutomaticDialogs(open = true) {
  useLayerCount('held', open)
}

export function useAppModalLayer(open: boolean) {
  useLayerCount('app', open)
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
