import { GitBranch, Globe, Heart, MessageSquareText, type LucideIcon } from 'lucide-react'
import { useState, type ComponentProps } from 'react'
import { Button, Group, Stack, Switch, Text, Title } from '@mantine/core'
import { useEditSettings, useSettings } from '@app/stores/settings'
import { TitleRow } from '@app/components/TitleRow'
import { InfoTip } from '@app/components/ui'
import { ExternalCue } from '@app/components/ExternalLink'
import { useResetGuide } from '@app/features/guide/guide'
import { desktopBridge } from '@app/api/desktop-bridge'
import { useAppUpdate } from '@app/stores/app-update'
import i18n, { t } from '@app/i18n'
import { AppUpdate } from './AppUpdate'
import { IconToy } from './IconToy'
import {
  ABOUT_SHEETS,
  AboutSheetDialog,
  openLink,
  sheetTitle,
  type AboutSheet,
} from './AboutSheets'
import styles from './about.module.scss'

interface LinkChipProps extends Omit<ComponentProps<'button'>, 'color'> {
  id: string
  label: string
  icon: LucideIcon
  external?: boolean
  tone?: 'accent' | 'danger'
}

/** A chip that opens a page, marked when that page is in the system browser. */
function LinkChip({
  id,
  label,
  icon: Icon,
  external,
  tone = 'accent',
  ...props
}: LinkChipProps) {
  return (
    <Button
      {...props}
      variant="default"
      radius="xl"
      data-setting={id}
      leftSection={<Icon size={14} color={`var(--${tone})`} aria-hidden />}
      rightSection={external && <ExternalCue />}
    >
      {label}
    </Button>
  )
}

/** The release part of the version; what a development build adds to it
 * (`-dev.<time>+<commit>`) is left to the technical details. */
const releaseVersion = (version: string) => version.split(/[-+]/)[0]

/** The app itself: its name and version, what it is and that it is
 * unofficial, updates, where it lives and how to support it; where its data
 * comes from, privacy, licenses and the technical details open over it. A
 * page of its own, under Settings in the rail. */
export function About() {
  const settings = useSettings()
  const { set } = useEditSettings()
  const { status, download } = useAppUpdate()
  const resetGuide = useResetGuide()
  const [sheet, setSheet] = useState<AboutSheet | null>(null)
  const setAutomatic = (on: boolean) => {
    set('automaticAppUpdates', on)
    // Turned on with a release already found: fetch it now rather than at
    // Core's next check.
    if (on && status?.phase === 'available' && status.version)
      void download(status.version)
  }
  return (
    <Stack variant="column" gap={0}>
      <TitleRow nav />
      <div className={styles.aboutCanvas}>
        <div className={styles.aboutLayout}>
          <section className={styles.aboutIntro}>
            <Text fw={600} c="muted">
              {t('settings.main.about')}
            </Text>
            <Title order={1} className={styles.aboutName}>
              Isct<span className={styles.aboutMark}>Companion</span>
            </Title>
            <Text size="lg" c="muted" className={styles.aboutTagline}>
              {t('about.tagline')}
            </Text>
            <Text size="sm" c="muted" mt="space2">
              {t('about.unofficial')}
            </Text>

            <AppUpdate />
            <Group mt="space7">
              <Switch
                wrapperProps={{ 'data-setting': 'update-checks' }}
                label={t('appUpdate.checkAutomatically')}
                checked={settings.appUpdateChecks ?? true}
                onChange={(event) => set('appUpdateChecks', event.currentTarget.checked)}
              />
              <Group gap="space2" data-setting="automatic-updates">
                <Switch
                  label={t('settings.about.automaticUpdates')}
                  checked={settings.automaticAppUpdates ?? false}
                  disabled={!status?.signedUpdates}
                  onChange={(event) => setAutomatic(event.currentTarget.checked)}
                />
                <InfoTip label={t('settings.about.automaticUpdates')}>
                  {t('settings.about.downloadInTheBackgroundAnd')}
                </InfoTip>
              </Group>
              <Button variant="subtle" data-setting="guide" onClick={resetGuide}>
                {t('settings.main.showWelcomeAndTipsAgain')}
              </Button>
            </Group>
            {status && !status.signedUpdates && (
              <Text size="sm" c="muted" mt="space3">
                {t('settings.about.automaticInstallationRequiresAnUpdate')}
              </Text>
            )}

            <Group align="baseline" fz="sm" c="muted" className={styles.aboutMeta}>
              <span>
                {t('settings.about.version')}{' '}
                <Text component="span" inherit c="ink" fw={600}>
                  {releaseVersion(__APP_VERSION__)}
                </Text>
              </span>
              <span>{t('about.meta')}</span>
            </Group>

            <Group
              component="nav"
              gap="space3"
              mt="space7"
              pt="space7"
              className={styles.aboutLinks}
            >
              <LinkChip
                id="website"
                label={t('about.website')}
                icon={Globe}
                external
                onClick={openLink('website')}
              />
              <LinkChip
                id="github"
                label={t('about.source')}
                icon={GitBranch}
                external
                onClick={openLink('source')}
              />
              <LinkChip
                id="feedback"
                label={t('about.feedback')}
                icon={MessageSquareText}
                onClick={() =>
                  void desktopBridge.openFeedbackForm('general', i18n.language)
                }
              />
              <LinkChip
                id="sponsor"
                label={t('about.sponsor')}
                icon={Heart}
                tone="danger"
                external
                onClick={openLink('sponsor')}
              />
            </Group>
            {/* The pages a student rarely needs, as quiet text links: the
                technical details keep build hashes off the page itself. */}
            <Group component="nav" gap="space2" mt="space4">
              {ABOUT_SHEETS.map((id) => (
                <Button
                  variant="subtle"
                  key={id}
                  data-setting={id}
                  aria-haspopup="dialog"
                  onClick={() => setSheet(id)}
                >
                  {sheetTitle(id)}
                </Button>
              ))}
            </Group>
          </section>
          <IconToy className={styles.aboutToy} />
        </div>
      </div>
      <AboutSheetDialog sheet={sheet} onClose={() => setSheet(null)} />
    </Stack>
  )
}
