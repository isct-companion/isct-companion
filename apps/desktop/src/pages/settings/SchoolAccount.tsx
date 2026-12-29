import { useState } from 'react'
import {
  Badge,
  Box,
  Button,
  Group,
  SimpleGrid,
  Stack,
  Text,
  TextInput,
} from '@mantine/core'
import { desktopBridge } from '@app/api/desktop-bridge'
import { schoolSessions } from '@app/api/school-session'
import { type BadgeColor, FormActions } from '@app/components/ui'
import { useHoldAutomaticDialogs } from '@app/components/ui/modal-state'
import { usePageNavigate } from '@app/features/navigation'
import { OtpSetupInput } from '@app/features/school-account/OtpSetupInput'
import { SavedPasswordInput } from '@app/features/school-account/saved-secret'
import {
  sessionDetails,
  retryWaitText,
  sessionText,
  signInReason,
  signInText,
} from '@app/features/sync/sync-text'
import type {
  CredentialAvailability,
  SchoolAuthProfile,
  SchoolConnectOutcome,
  SchoolProfileSession,
  SchoolSessionState,
  SchoolSite,
  SchoolWebEntry,
  SignInRecovery,
} from '@app/generated/persistence'
import { focusFirstError } from '@app/hooks/use-submission-guard'
import i18n, { t, type MessageKey } from '@app/i18n'
import { paths } from '@app/lib/paths'
import { requestSchoolWeb } from '@app/platform/school-web-request'
import { notify } from '@app/stores/notifications'
import { MatrixEditor } from './MatrixEditor'
import { useSchoolAccount, type SchoolAccountProps } from './use-school-account'
import styles from './settings.module.scss'

const SESSION_TONE: Record<SchoolSessionState, BadgeColor> = {
  'not-configured': 'muted',
  normal: 'ok',
  'signing-in': 'accent',
  refused: 'danger',
  'needs-web': 'warn',
  unavailable: 'warn',
}

const PORTAL: Record<SchoolAuthProfile, SchoolSite> = {
  science: 'science-portal',
  'tokyo-tech': 'tokyo-portal',
}

const OUTCOME_COLOR: Record<SchoolConnectOutcome['kind'], BadgeColor> = {
  connected: 'ok',
  refused: 'danger',
  'needs-web': 'warn',
  unreachable: 'warn',
  'not-saved': 'danger',
  stopped: 'muted',
}

const VAULT_PROBLEMS: Partial<
  Record<CredentialAvailability, { color: BadgeColor; text: MessageKey }>
> = {
  missing: {
    color: 'danger',
    text: 'settings.schoolAccounts.savedCredentialsAreMissingFrom',
  },
  'access-denied': {
    color: 'warn',
    text: 'settings.schoolAccounts.theSystemCredentialVaultIs',
  },
}

/** What the form says about its last Connect. Only `connected` saved the
 * entered credentials; every other outcome says they were not saved. */
const connectOutcomeText = ({ kind, presentation }: SchoolConnectOutcome) => {
  const reason = signInReason(presentation, i18n.language)
  const state = signInText(presentation, i18n.language)
  return kind === 'refused' || kind === 'needs-web'
    ? [reason ?? state, t('schoolSession.connect.notSaved')].join(' ')
    : [state, reason].filter(Boolean).join(' · ')
}

const detailsColor = ({ state, maintenance }: SchoolProfileSession): BadgeColor => {
  if (state === 'refused') return 'danger'
  return maintenance || SESSION_TONE[state] === 'warn' ? 'warn' : 'muted'
}

/** Shows a school site on the Web page, signed in unless `entry` says
 * otherwise. */
function useShowLoginPage() {
  const navigate = usePageNavigate()
  return (site: SchoolSite, entry?: SchoolWebEntry) => {
    requestSchoolWeb({ site, entry })
    void navigate(paths.web())
  }
}

export function SchoolAccount(props: SchoolAccountProps) {
  const { profile, title, summary } = props
  const account = useSchoolAccount(props)
  const { session, form, draft, edit, outcome, busy, scanning } = account
  const showLoginPage = useShowLoginPage()
  // The update prompt and other automatic dialogs never cover the form while
  // the person signs in.
  useHoldAutomaticDialogs()

  const vaultProblem = VAULT_PROBLEMS[summary.availability]
  const canForget = (summary.saved || summary.hasOtp) && !session?.signOutPending
  const recovery = session?.presentation.recovery ?? []
  const outcomeRecovery = outcome?.presentation.recovery ?? []

  const openOtpSetup = () => {
    edit({ otpSecret: '' })
    showLoginPage('science-portal', { kind: 'otpSetup', username: draft.username })
  }

  return (
    <Box
      component="section"
      className={styles.schoolAccount}
      pt="space6"
      pb="space8"
      data-setting={profile}
    >
      <Group component="header" justify="space-between" wrap="nowrap">
        <Text fw={700}>{title}</Text>
        {session && (
          <Badge
            color={session.signOutPending ? 'warn' : SESSION_TONE[session.state]}
            title={session.problem?.message}
          >
            {sessionText(session, i18n.language)}
          </Badge>
        )}
      </Group>
      {session && (
        <SessionNotes
          profile={profile}
          session={session}
          busy={busy}
          scanning={scanning}
          onFinishSignOut={() => void account.finishSignOut()}
        />
      )}
      {form.errors.root && (
        <Text c="danger" size="sm" role="alert">
          {form.errors.root}
        </Text>
      )}
      {vaultProblem && (
        <Text c={vaultProblem.color} size="sm">
          {t(vaultProblem.text)}
        </Text>
      )}
      {/* A form, so Enter in any field connects. */}
      <form onSubmit={form.onSubmit(account.connect, focusFirstError)}>
        <Stack mt="space6">
          <SimpleGrid cols={2} spacing="space5">
            <TextInput
              label={t('settings.schoolAccounts.id')}
              value={draft.username}
              autoCapitalize="none"
              autoComplete="username"
              onChange={(event) => edit({ username: event.target.value })}
            />
            {/* A saved secret shows as fixed dots; typing replaces it, blank keeps it. */}
            <SavedPasswordInput
              label={t('settings.main.password')}
              saved={account.savedPassword}
              kept={summary.saved}
              value={draft.password}
              autoComplete="current-password"
              onEdit={(password) => edit({ password })}
            />
          </SimpleGrid>
          {profile === 'science' && (
            <OtpSetupInput
              value={draft.otpSecret}
              saved={summary.hasOtp}
              otpOnly={!summary.saved}
              canShowCode={!session?.signOutPending}
              disabled={busy}
              onScanState={account.setScanning}
              openSetup={openOtpSetup}
              onChange={(otpSecret) => edit({ otpSecret })}
            />
          )}
          {profile === 'tokyo-tech' && (
            <MatrixEditor
              value={draft.matrix}
              saved={
                summary.hasMatrix && !account.replacingMatrix
                  ? account.savedMatrix
                  : undefined
              }
              disabled={busy}
              error={form.errors.matrix}
              onScanState={account.setScanning}
              onBeginEdit={account.replaceMatrix}
              onChange={(matrix) => edit({ matrix })}
              onKeepSaved={
                summary.hasMatrix && account.replacingMatrix
                  ? account.keepSavedMatrix
                  : undefined
              }
            />
          )}
          <FormActions
            start={
              canForget && (
                <Button
                  variant="subtle"
                  color="danger"
                  ml="-space6"
                  disabled={busy || scanning}
                  onClick={() => void account.forget()}
                >
                  {t('settings.schoolAccounts.forget')}
                </Button>
              )
            }
            submit={account.offersConnect && t('tools.campusWifi.connect')}
            submitProps={{ disabled: !account.canConnect, loading: busy }}
          />
        </Stack>
      </form>
      {outcome && (
        <div>
          <Text size="sm" c={OUTCOME_COLOR[outcome.kind]} role="status">
            {connectOutcomeText(outcome)}
          </Text>
          {!outcomeRecovery.every((action) => recovery.includes(action)) && (
            <SchoolPageButtons profile={profile} recovery={outcomeRecovery} />
          )}
        </div>
      )}
    </Box>
  )
}

interface SessionNotesProps {
  profile: SchoolAuthProfile
  session: SchoolProfileSession
  busy: boolean
  scanning: boolean
  onFinishSignOut: () => void
}

/** Under the account's name: why it is not signed in, and what to do about it. */
function SessionNotes({
  profile,
  session,
  busy,
  scanning,
  onFinishSignOut,
}: SessionNotesProps) {
  const [retrying, setRetrying] = useState(false)
  const { recovery } = session.presentation
  const details = sessionDetails(profile, session, i18n.language)
  const retryWait = retryWaitText(session.presentation, i18n.language)
  const hasNotes =
    details.length > 0 || recovery.some((action) => action !== 'finish-sign-out')

  const retry = async () => {
    setRetrying(true)
    try {
      await schoolSessions.retry(desktopBridge, profile)
    } catch (error) {
      notify.error(error)
    } finally {
      setRetrying(false)
    }
  }

  return (
    <>
      {hasNotes && (
        <Group gap="space3" mt="space4">
          <Text size="xs" flex={1} c={detailsColor(session)}>
            {details.join(' ')}
          </Text>
          <SchoolPageButtons profile={profile} recovery={recovery} />
          {recovery.includes('retry') && !session.signOutPending && (
            <Button
              variant="subtle"
              size="compact-xs"
              disabled={busy || retrying || Boolean(retryWait)}
              loading={retrying}
              onClick={() => void retry()}
            >
              {retryWait ?? t('common.retry')}
            </Button>
          )}
        </Group>
      )}
      {recovery.includes('finish-sign-out') && (
        <Group gap="space3" mt="space4">
          <Text size="xs" c="warn" flex={1}>
            {t('settings.schoolAccounts.signOutUnfinished')}
          </Text>
          <Button
            variant="subtle"
            size="compact-xs"
            color="danger"
            disabled={busy || scanning}
            onClick={onFinishSignOut}
          >
            {t('settings.schoolAccounts.finishSignOut')}
          </Button>
        </Group>
      )}
      {/* Under Retry: why a refused account may only need it once. */}
      {session.state === 'refused' && (
        <Text size="xs" c="muted" ta="end" mt="space1">
          {t('schoolSession.retry.otherDevice')}
        </Text>
      )}
    </>
  )
}

interface SchoolPageButtonsProps {
  profile: SchoolAuthProfile
  recovery: readonly SignInRecovery[]
}

/** The school pages on which the person can put a sign-in right. */
function SchoolPageButtons({ profile, recovery }: SchoolPageButtonsProps) {
  const showLoginPage = useShowLoginPage()
  return (
    <>
      {recovery.includes('set-up-otp-on-portal') && (
        <Button
          variant="subtle"
          size="compact-xs"
          onClick={() => showLoginPage('science-portal', { kind: 'unsigned' })}
        >
          {t('schoolSession.openPortal')}
        </Button>
      )}
      {recovery.includes('open-school-page') && (
        <Button
          variant="subtle"
          size="compact-xs"
          onClick={() => showLoginPage(PORTAL[profile])}
        >
          {t('settings.schoolAccounts.showPage')}
        </Button>
      )}
      {recovery.includes('open-lms') && (
        <Button
          variant="subtle"
          size="compact-xs"
          onClick={() => showLoginPage('science-lms')}
        >
          {t('settings.schoolAccounts.showPage')}
        </Button>
      )}
    </>
  )
}
