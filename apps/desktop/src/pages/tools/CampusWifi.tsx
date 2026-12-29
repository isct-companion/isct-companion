import { Wifi } from 'lucide-react'
import { useState } from 'react'
import { Button, Progress } from '@mantine/core'
import { t, type MessageKey } from '@app/i18n'
import {
  CAMPUS_WIFI_STEPS,
  desktopBridge,
  type CampusWifiOutcome,
  type CampusWifiStatus,
  type CampusWifiStep,
} from '@app/api/desktop-bridge'
import { InfoTip } from '@app/components/ui'
import { confirmAction } from '@app/components/confirm'
import { ToolCard, type ToolTone } from './ToolCard'
import { useToolRun } from './use-tool-run'

const OUTCOME_TEXT: Record<Exclude<CampusWifiOutcome, 'science-tokyo-x'>, MessageKey> = {
  'signed-in': 'tools.campusWifi.signedInToScienceTokyo',
  'already-online': 'tools.campusWifi.alreadyConnected',
  'needs-account': 'tools.campusWifi.saveTheTokyoTechPortal',
  rejected: 'tools.campusWifi.thePortalRefusedTheTokyo',
}

const STEP_TEXT: Record<CampusWifiStep, MessageKey> = {
  joining: 'tools.campusWifi.joiningScienceTokyo',
  'opening-portal': 'tools.campusWifi.openingTheSignInPage',
  'signing-in': 'common.signingIn',
  verifying: 'tools.campusWifi.waitingForTheNetworkTo',
}

const STATUS_TEXT: Record<CampusWifiStatus, MessageKey> = {
  'signed-in': 'tools.campusWifi.signedInToScienceTokyo',
  'science-tokyo-x': 'tools.campusWifi.scienceTokyoXNoSignIn',
  'sign-in-required': 'tools.campusWifi.signInRequired',
  other: 'tools.campusWifi.notOnCampusWifi',
}

const STATUS_TONE: Partial<Record<CampusWifiStatus, ToolTone>> = {
  'signed-in': 'ok',
  'sign-in-required': 'warn',
}

/**
 * ScienceTokyo Wi-Fi: one sign-in per click, nothing in the background. The
 * Wi-Fi state is read each time the page or the window is shown again, and
 * on Check again.
 */
export function CampusWifi() {
  const {
    status,
    setStatus,
    checking,
    running: connecting,
    run,
    result,
    checkAgain,
  } = useToolRun<CampusWifiStatus>(desktopBridge.campusWifiStatus)
  const [step, setStep] = useState<CampusWifiStep>()
  const connected = status === 'signed-in'

  /** Whether it stopped at ScienceTokyoX, for the person to decide. */
  const connect = async (leaveScienceTokyoX: boolean) => {
    let onScienceTokyoX = false
    await run(async () => {
      const outcome = await desktopBridge.campusWifiConnect(leaveScienceTokyoX, setStep)
      onScienceTokyoX = outcome === 'science-tokyo-x'
      if (onScienceTokyoX) setStatus('science-tokyo-x')
      if (outcome === 'signed-in' || outcome === 'already-online') setStatus('signed-in')
      return outcome && outcome !== 'science-tokyo-x'
        ? () => t(OUTCOME_TEXT[outcome])
        : undefined
    })
    setStep(undefined)
    return onScienceTokyoX
  }

  // ScienceTokyoX needs no sign-in, so leaving it is the user's call.
  const start = async () => {
    if (!(await connect(false))) return
    const leave = await confirmAction(
      t('tools.campusWifi.onScienceTokyoXSwitch'),
      t('tools.campusWifi.switch'),
      { title: t('tools.campusWifi.switchToScienceTokyo'), danger: false }
    )
    if (leave) await connect(true)
  }

  // Stages report when they start; the bar sits midway through the current one.
  const progress = step
    ? ((CAMPUS_WIFI_STEPS.indexOf(step) + 0.5) / CAMPUS_WIFI_STEPS.length) * 100
    : 0
  const line = checking
    ? t('settings.academicCalendar.checking')
    : status && t(STATUS_TEXT[status])
  // Colour follows the state shown, never an outcome line still on screen.
  const settled = !connecting && !checking && !result
  return (
    <ToolCard
      icon={Wifi}
      title="tools.campusWifi.campusWiFi"
      info={
        <InfoTip label={t('tools.campusWifi.wifiRulesLabel')}>
          {t('tools.campusWifi.wifiRules')}
        </InfoTip>
      }
      status={
        connecting ? (
          <>
            {t(step ? STEP_TEXT[step] : 'tools.campusWifi.connecting')}
            <Progress
              mt="space4"
              value={progress}
              size="sm"
              animated
              transitionDuration={300}
            />
          </>
        ) : (
          (result ?? line)
        )
      }
      tone={settled && status ? STATUS_TONE[status] : undefined}
      note={t('tools.campusWifi.wifiHint')}
      actions={
        <>
          {checkAgain}
          {/* Signed in, there is nothing to press until the sign-in expires. */}
          {!connected && (
            <Button
              disabled={!status || checking || connecting}
              onClick={() => void start()}
            >
              {t(connecting ? 'tools.campusWifi.connecting' : 'tools.campusWifi.connect')}
            </Button>
          )}
        </>
      }
    />
  )
}
