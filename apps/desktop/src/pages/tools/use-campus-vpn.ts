import { useMutation } from '@tanstack/react-query'
import { useEffect, useState } from 'react'
import { desktopBridge, type VpnStatus } from '@app/api/desktop-bridge'
import { deviceClient } from '@app/api/device-client'
import { confirmAction } from '@app/components/confirm'
import { vpnErrorText } from '@app/features/campus-vpn/vpn-text'
import { t, type MessageKey } from '@app/i18n'
import { notify } from '@app/stores/notifications'
import { saveVpnOnDemand, saveVpnPublishers } from '@app/stores/vpn-settings'

/** Helper states an install fixes: none yet, an older one, one the system
 * does not start or one from another copy of the app, or one that does not
 * answer (installing registers the daemon afresh from this app). */
const INSTALL_FIXES = new Set([
  'helper_not_installed',
  'helper_outdated',
  'helper_not_starting',
  'helper_elsewhere',
  'helper_unreachable',
])

export const installFixes = ({ error }: VpnStatus) =>
  Boolean(error && INSTALL_FIXES.has(error))

const HELPER_ACTION: Record<string, MessageKey> = {
  helper_outdated: 'tools.campusWifi.vpnUpdate',
  helper_needs_approval: 'tools.campusWifi.vpnAllow',
  helper_not_starting: 'tools.campusWifi.vpnRepair',
  helper_elsewhere: 'tools.campusWifi.vpnRepair',
}

/** The button that installs, updates, repairs or allows the helper. */
export const helperActionText = ({ error }: VpnStatus) =>
  t(HELPER_ACTION[error ?? ''] ?? 'tools.campusWifi.vpnInstall')

/** The campus VPN as the helper reports it, and what a press does. */
export function useCampusVpn() {
  const [vpn, setVpn] = useState<VpnStatus>()
  // One action at a time; a failed one shows as a toast.
  const { mutate: act, isPending: busy } = useMutation(
    {
      mutationFn: (action: () => Promise<void>) => action(),
      onError: (error) => notify.error(error),
    },
    deviceClient
  )
  useEffect(() => desktopBridge.onVpnStatus(setVpn), [])

  /** Installs the helper; the status after it when it can be used. A helper
   * that cannot start the tunnel is shown as such and goes no further: a
   * connect would spend a one-time login on it. */
  const install = async () => {
    const next = await desktopBridge.vpnInstall()
    const stillBroken = installFixes(next)
    // Waiting for the person to allow it (macOS Login Items), or a registration
    // only their reset and restart clears, which the card says.
    const needsPerson =
      next.error === 'helper_needs_approval' || next.error === 'helper_registration_stuck'
    if (!stillBroken && !needsPerson) return next
    setVpn(next)
    // What to try next, so the same button is not pressed in a loop.
    if (stillBroken) {
      const repaired =
        next.error === 'helper_not_starting' || next.error === 'helper_elsewhere'
      notify.info(
        t(
          repaired
            ? 'tools.campusWifi.vpnRepairDidNotTake'
            : 'tools.campusWifi.vpnInstallDidNotTake'
        )
      )
    }
    return undefined
  }

  /** The helper, installed or updated once with the person's consent; nothing
   * when they declined or it cannot be used yet. */
  const readyHelper = async () => {
    const next = await desktopBridge.vpnStatus()
    // Allowed by now, or System Settings opens at it once more.
    if (next.error === 'helper_needs_approval') return install()
    if (!installFixes(next)) return next
    const confirmed = await confirmAction(
      next.error === 'helper_not_installed'
        ? t('tools.campusWifi.vpnInstallNeeded')
        : vpnErrorText(next),
      helperActionText(next),
      { title: t('tools.campusWifi.campusVpn'), danger: false }
    )
    return confirmed ? install() : undefined
  }

  const connect = async () => {
    const next = await readyHelper()
    if (!next) return
    setVpn(next)
    // Any error here is the last attempt's, which the helper keeps reporting
    // until the next start. `vpn_connect` itself stops on a helper it cannot
    // use, before it spends a login.
    if (next.state === 'connected') return
    // On campus the school's network reaches campus hosts already; a
    // tunnel would only take one of its few VPN ports.
    if (
      next.onCampus &&
      !(await confirmAction(
        t('tools.campusWifi.vpnOnCampusBody'),
        t('tools.campusWifi.vpnConnectAnyway'),
        { title: t('tools.campusWifi.vpnOnCampusTitle'), danger: false }
      ))
    )
      return
    setVpn({ state: 'connecting' })
    const outcome = await desktopBridge.vpnConnect()
    setVpn(outcome)
    if (outcome.error) notify.info(vpnErrorText(outcome))
  }

  const disconnect = async () => setVpn(await desktopBridge.vpnDisconnect())

  // The helper only: automatic management connects by itself once it is there.
  // The card already says what is wrong and names the press, so it asks nothing
  // more.
  const installHelper = async () => {
    const next = await install()
    if (next) setVpn(next)
  }

  // Standby needs the current helper, as a connect does.
  const setOnDemand = async (enabled: boolean) => {
    if (enabled && !(await readyHelper())) return
    setVpn(await desktopBridge.vpnOnDemand(enabled))
    await saveVpnOnDemand(enabled)
  }

  // Core normalizes the list before it is saved, so an entry it could not
  // read is what the returned one leaves out.
  const setPublishers = async (list?: string[]) => {
    const next = await desktopBridge.vpnPublishers(list ?? null)
    setVpn(next)
    await saveVpnPublishers(next.publishersDefault ? undefined : next.publishers)
    return next
  }

  return {
    vpn,
    busy,
    connect: () => act(connect),
    disconnect: () => act(disconnect),
    installHelper: () => act(installHelper),
    setOnDemand: (enabled: boolean) => act(() => setOnDemand(enabled)),
    setPublishers,
  }
}
