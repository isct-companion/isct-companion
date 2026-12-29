import { useEffect } from 'react'
import { desktopBridge } from '@app/api/desktop-bridge'
import { vpnNoticeText } from '@app/features/campus-vpn/vpn-text'
import { saveVpnOnDemand } from '@app/stores/vpn-settings'

/** Campus VPN reminders come whichever page is open; the system notification
 * is worded in the UI language. */
export function useVpnNotices() {
  useEffect(
    () =>
      desktopBridge.onVpnNotice((notice) => {
        const [title, body] = vpnNoticeText(notice)
        void desktopBridge.notify(title, body).catch(() => undefined)
        // Retrying cannot fix it; the next launch must not try again.
        if (notice.kind === 'demandStopped') void saveVpnOnDemand(false)
      }),
    []
  )
}
