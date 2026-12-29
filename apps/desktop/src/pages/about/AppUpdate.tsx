import { Button, Group, Text } from '@mantine/core'
import { desktopBridge, type AppUpdateStatus } from '@app/api/desktop-bridge'
import { failureText } from '@app/api/native-error'
import { ExternalCue } from '@app/components/ExternalLink'
import { ErrorBanner } from '@app/components/ui'
import { t, type MessageKey } from '@app/i18n'
import { lastInstallText } from '@app/lib/app-update-text'
import { openExternalUrl } from '@app/platform/external-url'
import { useAppUpdate } from '@app/stores/app-update'
import { workspaceStore } from '@app/stores/workspace'
import styles from './about.module.scss'

type Phase = AppUpdateStatus['phase'] | 'checking'

/** Idle has no status line: the button beside it already says it. */
const PHASE_TEXT: Record<Exclude<Phase, 'idle'>, MessageKey> = {
  checking: 'settings.about.checkingForUpdates',
  current: 'settings.about.youreUpToDate',
  available: 'settings.about.updateAvailable',
  downloading: 'settings.about.downloadingUpdate',
  ready: 'settings.about.updateReadyToInstall',
  error: 'settings.about.updateCheckFailed',
}

const PHASE_COLOR: Partial<Record<Phase, 'accent' | 'danger'>> = {
  available: 'accent',
  ready: 'accent',
  error: 'danger',
}

/** Phases a check starts from: while one runs, the last answer is not shown. */
const CHECKED_FROM: readonly Phase[] = ['idle', 'current', 'error']

const megabytes = (bytes: number) => (bytes / 1024 / 1024).toFixed(1)

const progressText = ({ phase, progress }: AppUpdateStatus) => {
  if (phase !== 'downloading' || !progress) return undefined
  const total = progress.total ? ` / ${megabytes(progress.total)}` : ''
  return `${megabytes(progress.downloaded)}${total} MB`
}

const installAndQuit = async () => {
  await workspaceStore.flush()
  await desktopBridge.installAppUpdate()
}

/** Where updating the app stands, and the one press that moves it on. */
export function AppUpdate() {
  const { status, pending, check, download } = useAppUpdate()
  const last = status?.phase ?? 'idle'
  const phase = pending && CHECKED_FROM.includes(last) ? 'checking' : last
  const line = [
    phase !== 'idle' && t(PHASE_TEXT[phase]),
    status?.version,
    status && progressText(status),
    status?.phase === 'error' && status.failure && failureText(status.failure),
  ]

  const button = () => {
    if (status?.phase === 'ready')
      return (
        <Button onClick={installAndQuit}>{t('settings.about.installAndQuit')}</Button>
      )
    if (status?.phase !== 'available')
      return (
        <Button variant="light" disabled={pending} onClick={() => void check()}>
          {t('settings.about.checkForUpdates')}
        </Button>
      )
    const { signedUpdates, version, releaseUrl } = status
    const get = () => {
      if (signedUpdates && version) void download(version)
      else void openExternalUrl(releaseUrl).catch(() => undefined)
    }
    return (
      <Button onClick={get}>
        {t(
          signedUpdates
            ? 'settings.about.downloadUpdate'
            : 'settings.about.downloadFromReleases'
        )}
        {!signedUpdates && <ExternalCue />}
      </Button>
    )
  }

  return (
    <>
      <Group
        wrap="nowrap"
        className={styles.aboutUpdate}
        data-setting="updates"
        role="group"
        aria-label={t('settings.about.appUpdates')}
      >
        {button()}
        <Text
          size="sm"
          lh={1.4}
          c={PHASE_COLOR[phase] ?? 'muted'}
          flex={1}
          miw={0}
          className={styles.aboutStatus}
          role="status"
          data-phase={phase}
        >
          {line.filter(Boolean).join(' · ')}
        </Text>
      </Group>
      {status?.lastInstall && status.lastInstall.outcome !== 'installed' && (
        <ErrorBanner
          onRetry={() => void (status.version ? download(status.version) : check())}
        >
          {lastInstallText(status.lastInstall)}
        </ErrorBanner>
      )}
    </>
  )
}
