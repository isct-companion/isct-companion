import { useState, type ReactNode } from 'react'
import { CircleAlert, Clock, KeyRound, UserRound, X, type LucideIcon } from 'lucide-react'
import { Button, Group, Text } from '@mantine/core'
import { useOpenSettings } from '@app/features/navigation'
import { CoverPanel, IconButton } from '@app/components/ui'
import i18n, { t, type MessageKey } from '@app/i18n'
import { timedText } from '@app/features/sync/sync-text'
import { desktopBridge } from '@app/api/desktop-bridge'
import type {
  SchoolAuthProfile,
  SchoolSite,
  SchoolWebPage,
  SchoolWebProblem,
} from '@app/generated/persistence'
import styles from './school-web.module.scss'

/** What each control of a surface is told: the site it shows, Core's page of
 * it, and where a failure goes. */
export interface SchoolWebProps {
  site: SchoolSite
  page: SchoolWebPage | undefined
  onError: (error: unknown) => void
}

const problemLook: Record<
  SchoolWebProblem,
  { tone: 'warn' | 'danger'; icon: LucideIcon }
> = {
  unreachable: { tone: 'warn', icon: Clock },
  rejected: { tone: 'danger', icon: KeyRound },
  storage: { tone: 'danger', icon: CircleAlert },
  'still-sign-in': { tone: 'danger', icon: UserRound },
}

export const accountName: Record<SchoolAuthProfile, MessageKey> = {
  science: 'settings.registry.scienceTokyoAccount',
  'tokyo-tech': 'settings.registry.tokyoTechAccount',
}

/**
 * Core signing the view in, or why that stopped (slotledger hhdakh). It sits in
 * the element the native view covers, so it shows only while Core has the view
 * covered.
 */
export function SchoolWebPanel({ site, page, onError }: SchoolWebProps) {
  const openSettings = useOpenSettings()
  const access = page?.access
  if (!access) return null
  const manual = (
    <Button
      variant="subtle"
      onClick={() => void desktopBridge.cancelSchoolWebSignIn(site).catch(onError)}
    >
      {t('web.signIn.manual')}
    </Button>
  )
  if (access.kind === 'signing-in')
    return (
      <CoverPanel tone="accent" icon={UserRound} busy title={t('web.signIn.signingIn')}>
        {manual}
      </CoverPanel>
    )
  return (
    <CoverPanel
      {...problemLook[access.problem]}
      title={t(access.title as MessageKey)}
      time={
        access.time
          ? timedText('schoolSession.retryWhen', access.time, i18n.language)
          : undefined
      }
    >
      {access.action === 'update-password' && (
        <Button onClick={() => openSettings('accounts')}>
          {t('web.signIn.updatePassword')}
        </Button>
      )}
      {access.action === 'retry' && (
        <Button
          variant="light"
          onClick={() => void desktopBridge.reloadSchoolWeb(site).catch(onError)}
        >
          {t('common.retry')}
        </Button>
      )}
      {manual}
    </CoverPanel>
  )
}

/**
 * The saved account's card at the end of a surface's toolbar (slotledger
 * hhdakh): the native view leaves no room for it over the page. Closed, it
 * stays a small button until the page changes.
 */
export function SchoolWebAccountCard({ site, page, onError }: SchoolWebProps) {
  // The page the card was closed on, with its site: one surface shows
  // several sites' pages in turn.
  const [closedOn, setClosedOn] = useState<{
    site: SchoolSite
    url: string | null
  }>()
  if (!page?.signIn || page.access || !page.account) return null
  const name = t(accountName[page.account])
  if (closedOn?.site === site && closedOn.url === page.url)
    return (
      <IconButton
        variant="light"
        color="accent"
        radius="xl"
        size="var(--workspace-control-height)"
        label={t('web.signIn.oneTap')}
        onClick={() => setClosedOn(undefined)}
      >
        <UserRound size={16} aria-hidden />
      </IconButton>
    )
  return (
    <Group
      variant="tools"
      className={styles.webAccountCard}
      role="group"
      aria-label={name}
    >
      <UserRound size={16} aria-hidden />
      <Text size="sm" fw={600} c="ink" truncate>
        {name}
      </Text>
      <Button
        size="compact-xs"
        variant="white"
        onClick={() => void desktopBridge.reloadSchoolWeb(site).catch(onError)}
      >
        {t('web.signIn.oneTap')}
      </Button>
      <IconButton
        variant="tool"
        label={t('common.close')}
        onClick={() => setClosedOn({ site, url: page.url })}
      >
        <X aria-hidden />
      </IconButton>
    </Group>
  )
}

interface SchoolWebNavigationProps extends SchoolWebProps {
  icons: { back: ReactNode; forward: ReactNode; reload: ReactNode }
}

/**
 * Back, Forward and Reload for the page in front. Core decides what each
 * does (Back closes a popup at the start of its history); a button is
 * disabled only when Core says it would do nothing.
 */
export function SchoolWebNavigation({
  site,
  page,
  icons,
  onError,
}: SchoolWebNavigationProps) {
  const run = (step: (site: SchoolSite) => Promise<boolean>) =>
    void step(site).catch(onError)
  return (
    <>
      <IconButton
        variant="tool"
        label={t('common.previousPage')}
        disabled={!page?.back}
        onClick={() => run(desktopBridge.schoolWebBack)}
      >
        {icons.back}
      </IconButton>
      <IconButton
        variant="tool"
        label={t('common.nextPage')}
        disabled={!page?.forward}
        onClick={() => run(desktopBridge.schoolWebForward)}
      >
        {icons.forward}
      </IconButton>
      <IconButton
        variant="tool"
        label={t('common.reload')}
        onClick={() => run(desktopBridge.reloadSchoolWeb)}
      >
        {icons.reload}
      </IconButton>
    </>
  )
}
