import { Clock, Route, ShieldCheck } from 'lucide-react'
import { Button, Group, Switch, Text } from '@mantine/core'
import type { VpnStatus } from '@app/api/desktop-bridge'
import { InfoTip } from '@app/components/ui'
import { vpnErrorText } from '@app/features/campus-vpn/vpn-text'
import { useClock } from '@app/hooks/use-clock'
import { t, type MessageKey } from '@app/i18n'
import { jstClock } from '@app/lib/civil-date'
import { wallNow } from '@app/lib/clock'
import { ToolCard, type ToolTone } from './ToolCard'
import { helperActionText, installFixes, useCampusVpn } from './use-campus-vpn'
import { VpnPublishers } from './VpnPublishers'

/** The APM session's countdown as h:mm, or nothing when it is not known. */
const timeLeft = (expiresAt: string | null | undefined, now: number) => {
  const end = expiresAt ? Date.parse(expiresAt) : NaN
  if (Number.isNaN(end)) return undefined
  const minutes = Math.max(0, Math.floor((end - now) / 60_000))
  return `${Math.floor(minutes / 60)}:${String(minutes % 60).padStart(2, '0')}`
}

/** The one word for the state, as the card's status line says it. */
const vpnState = (
  vpn: VpnStatus,
  busy: boolean
): { key: MessageKey; tone?: ToolTone } => {
  if (vpn.error) return { key: 'tools.campusWifi.vpnBadgeError', tone: 'danger' }
  if (vpn.state === 'connected')
    return { key: 'tools.campusWifi.vpnBadgeConnected', tone: 'ok' }
  if (busy || vpn.state === 'connecting')
    return { key: 'tools.campusWifi.vpnBadgeConnecting', tone: 'accent' }
  if (vpn.onCampus) return { key: 'tools.campusWifi.vpnBadgeOnCampus' }
  if (vpn.demandPausedUntil)
    return { key: 'tools.campusWifi.vpnBadgePaused', tone: 'warn' }
  if (vpn.onDemand) return { key: 'tools.campusWifi.vpnBadgeStandby' }
  return { key: 'tools.campusWifi.vpnBadgeOff' }
}

/** A line only when something needs saying beyond the state. */
const vpnDetail = (vpn: VpnStatus) => {
  if (vpn.error) return vpnErrorText(vpn)
  if (!vpn.demandPausedUntil || vpn.state === 'connected') return undefined
  return t('tools.campusWifi.vpnPausedUntil', {
    time: jstClock(new Date(vpn.demandPausedUntil)),
  })
}

/**
 * The campus VPN: one press signs in to the APM with the saved Tokyo Tech
 * account and starts the tunnel, installing the helper once if it is needed.
 */
export function CampusVpn() {
  const { vpn, busy, connect, disconnect, installHelper, setOnDemand, setPublishers } =
    useCampusVpn()
  const connected = vpn?.state === 'connected'
  useClock(connected && Boolean(vpn?.expiresAt))
  const state = vpn && vpnState(vpn, busy)
  const remaining = connected ? timeLeft(vpn.expiresAt, wallNow()) : undefined

  const action = () => {
    if (vpn?.error === 'helper_registration_stuck') return null
    // The helper needs the person's consent to install in either mode.
    if (vpn && (vpn.error === 'helper_needs_approval' || installFixes(vpn)))
      return (
        // It takes the system several seconds.
        <Button variant="light" loading={busy} onClick={installHelper}>
          {helperActionText(vpn)}
        </Button>
      )
    // Automatic management connects and disconnects by itself: a press beside
    // it would only be undone by the next use.
    if (vpn?.onDemand) return null
    // Disconnect is a plain secondary press, so the connected state is read
    // from the status line, not from a green button.
    return connected ? (
      <Button variant="light" disabled={busy} onClick={disconnect}>
        {t('tools.campusWifi.vpnDisconnect')}
      </Button>
    ) : (
      <Button disabled={busy} onClick={connect}>
        {t('tools.campusWifi.vpnConnect')}
      </Button>
    )
  }

  if (vpn?.state === 'unavailable')
    return (
      <ToolCard
        icon={ShieldCheck}
        title="tools.campusWifi.campusVpn"
        status={t('tools.campusWifi.vpnUnavailable')}
      />
    )
  return (
    <ToolCard
      icon={ShieldCheck}
      title="tools.campusWifi.campusVpn"
      info={
        <InfoTip label={t('tools.campusWifi.vpnRulesLabel')}>
          {t('tools.campusWifi.vpnRules')}
        </InfoTip>
      }
      status={state && t(state.key)}
      tone={state?.tone}
      note={vpn && vpnDetail(vpn)}
      actions={
        <>
          {vpn && (
            // The person's choice sits apart from the press, on the left.
            <Switch
              mr="auto"
              label={t('tools.campusWifi.vpnOnDemand')}
              checked={Boolean(vpn.onDemand)}
              disabled={busy}
              onChange={(event) => setOnDemand(event.currentTarget.checked)}
            />
          )}
          {action()}
        </>
      }
    >
      {vpn && (
        <Group gap="space4" wrap="nowrap" mt="space4">
          <Route size={14} color="var(--muted)" aria-hidden />
          <Text size="xs" flex={1}>
            {t('tools.campusWifi.vpnRoutes', { count: vpn.publishers?.length ?? 0 })}
          </Text>
          <VpnPublishers
            publishers={vpn.publishers ?? []}
            isDefault={vpn.publishersDefault ?? true}
            onChange={setPublishers}
          />
        </Group>
      )}
      {remaining && (
        <Group gap="space4" wrap="nowrap">
          <Clock size={14} color="var(--muted)" aria-hidden />
          <Text size="xs">
            {t('tools.campusWifi.vpnSessionLeft', { time: remaining })}
          </Text>
        </Group>
      )}
    </ToolCard>
  )
}
