import { useEffect, useEffectEvent } from 'react'
import { Button } from '@mantine/core'
import { useOpenSettings } from '@app/features/navigation'
import { chooseAction } from '@app/components/confirm'
import { Notice } from '@app/components/ui'
import { t, type MessageKey } from '@app/i18n'
import { desktopBridge } from '@app/api/desktop-bridge'
import type { SchoolOtpEnrollment, SchoolOtpIntent } from '@app/generated/persistence'

type Stage = SchoolOtpEnrollment['stage']

const STAGE_TEXT: Record<Stage, MessageKey> = {
  'sign-in': 'otpEnrollment.signIn',
  checking: 'otpEnrollment.checking',
  'setting-up': 'otpEnrollment.settingUp',
  saving: 'otpEnrollment.saving',
  complete: 'otpEnrollment.complete',
  'account-mismatch': 'otpEnrollment.accountMismatch',
  incomplete: 'otpEnrollment.incomplete',
  unknown: 'otpEnrollment.unknown',
  'save-failed': 'otpEnrollment.saveFailed',
}

const UNDER_WAY: ReadonlySet<Stage> = new Set([
  'sign-in',
  'checking',
  'setting-up',
  'saving',
])

/** A setup under way changes the school account: it reads as more than a
 * hint, and interrupts nobody. */
const look = (stage: Stage) => {
  if (stage === 'complete') return { tone: 'ok', role: 'status' } as const
  if (UNDER_WAY.has(stage)) return { tone: 'warn', role: 'status' } as const
  return { tone: 'danger', role: 'alert' } as const
}

interface OtpNoticeProps {
  otp: SchoolOtpEnrollment
  onError: (error: unknown) => void
}

/** How setting up the one-time code on the school's page stands. */
export function OtpNotice({ otp, onError }: OtpNoticeProps) {
  const { id, stage, owner } = otp
  const openSettings = useOpenSettings()
  const send = (intent: SchoolOtpIntent) =>
    void desktopBridge.schoolOtpIntent(id, intent).catch(onError)
  // Nothing is left to do on the school's page, and the next step, adding the
  // code to another app, is in Settings. The old code no longer works, so the
  // person is told in a dialog that stays.
  const complete = stage === 'complete'
  const finish = useEffectEvent(() => {
    send('stop')
    openSettings('accounts')
    void chooseAction(t(STAGE_TEXT.complete), [{ id: 'done', label: t('common.done') }], {
      title: t('otpEnrollment.completeTitle'),
    })
  })
  useEffect(() => {
    if (complete) finish()
  }, [complete])
  return (
    <Notice
      data-web-notice
      data-otp-setup
      {...look(stage)}
      action={
        <>
          {stage === 'save-failed' && (
            <Button size="compact-xs" variant="subtle" onClick={() => send('retry-save')}>
              {t('otpEnrollment.retrySave')}
            </Button>
          )}
          {stage !== 'saving' && (
            <Button
              size="compact-xs"
              variant="subtle"
              color="muted"
              onClick={() => send('stop')}
            >
              {t(UNDER_WAY.has(stage) ? 'common.cancel' : 'common.done')}
            </Button>
          )}
        </>
      }
    >
      {t(STAGE_TEXT[stage], { account: owner ?? '' })}
    </Notice>
  )
}
