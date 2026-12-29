// First: a section's own rules come after the page's.
import { useCallback, useEffect, useState, type ComponentType } from 'react'
import { flushSync } from 'react-dom'
import { Group, Stack } from '@mantine/core'
import type { resolveCapabilities } from '@app/api/capabilities'
import { TitleRow } from '@app/components/TitleRow'
import { usePageNavigate } from '@app/features/navigation'
import { paths } from '@app/lib/paths'
import type { Section } from '@app/lib/route-contract'
import styles from './settings.module.scss'
import { SettingsTitleHost } from './parts'
import { AcademicCalendarSettings } from './AcademicCalendarSettings'
import { AgentSettings } from './AgentSettings'
import { AppearanceSettings } from './AppearanceSettings'
import { GeneralSettings } from './GeneralSettings'
import { ClassTimesSettings } from './ClassTimesSettings'
import { BackupSettings } from './BackupSettings'
import { CloudBackups } from './CloudBackups'
import { DataUpdatesSettings } from './DataUpdatesSettings'
import { DiagnosticsSettings } from './DiagnosticsSettings'
import { FilesSettings } from './FilesSettings'
import { NotificationSettings } from './NotificationSettings'
import { SchoolAccounts } from './SchoolAccounts'
import { SettingsNav } from './SettingsNav'
import { SiteStylesSettings } from './SiteStylesSettings'
import { StudyProfileSettings } from './StudyProfileSettings'
import { settingsSection, type SectionContext } from './registry'
import { SettingsPageContext } from './settings-page'

const SECTION_PAGES: Record<Section, ComponentType> = {
  general: GeneralSettings,
  accounts: SchoolAccounts,
  study: StudyProfileSettings,
  notifications: NotificationSettings,
  calendar: AcademicCalendarSettings,
  'class-times': ClassTimesSettings,
  appearance: AppearanceSettings,
  files: FilesSettings,
  backup: BackupSettings,
  'cloud-backups': CloudBackups,
  sources: DataUpdatesSettings,
  agent: AgentSettings,
  extensions: SiteStylesSettings,
  diagnostics: DiagnosticsSettings,
}

/** Unfolds, scrolls to and flashes the row a search result names, once its
 * section is on screen. */
function useRevealSetting(current: Section) {
  const [target, setTarget] = useState<{ id: string }>()
  useEffect(() => {
    if (!target) return
    const frame = requestAnimationFrame(() => {
      const row = document.querySelector<HTMLElement>(
        `[data-settings-pane] [data-setting="${target.id}"]`
      )
      if (!row) return
      // Once: coming back to the section later is not a search.
      setTarget(undefined)
      // Unfolded before the scroll, which needs the row laid out.
      flushSync(() =>
        row
          .closest('[data-disclosure]')
          ?.querySelector<HTMLElement>(':scope > [aria-expanded="false"]')
          ?.click()
      )
      row.scrollIntoView({ block: 'center', behavior: 'smooth' })
      row.classList.add(styles.settingFlash!)
      window.setTimeout(() => row.classList.remove(styles.settingFlash!), 1600)
    })
    return () => cancelAnimationFrame(frame)
  }, [target, current])
  return (id: string) => setTarget({ id })
}

interface SettingsProps {
  caps: ReturnType<typeof resolveCapabilities>
  /** Until then a section the device may lack is kept. */
  capabilitiesReady: boolean
  /** The section the address names. */
  section: Section
}

export function Settings({ caps, capabilitiesReady, section }: SettingsProps) {
  const navigate = usePageNavigate()
  const [query, setQuery] = useState('')
  const [titleHost, setTitleHost] = useState<HTMLElement | null>(null)
  const context: SectionContext = {
    extensionsAvailable:
      !capabilitiesReady || caps['site-customization'].support === 'supported',
  }
  const current = settingsSection(section, context)
  const SectionPage = SECTION_PAGES[current]
  const reveal = useRevealSetting(current)

  const showSection = useCallback(
    (next: Section) => void navigate(paths.settings(next), { replace: true }),
    [navigate]
  )
  useEffect(() => {
    if (current !== section) showSection(current)
  }, [current, section, showSection])

  const open = (next: Section, id?: string) => {
    showSection(next)
    if (id) reveal(id)
    setQuery('')
  }

  return (
    <Group gap={0} align="stretch" wrap="nowrap" flex={1} miw={0} mih={0}>
      <SettingsNav
        current={current}
        context={context}
        query={query}
        setQuery={setQuery}
        open={open}
      />
      <Stack gap={0} flex={1} miw={0} mih={0}>
        <TitleRow>
          {/* In line with the page under it. */}
          <Group
            gap="space3"
            wrap="nowrap"
            flex={1}
            miw={0}
            ps="space6"
            ref={setTitleHost}
          />
        </TitleRow>
        <SettingsTitleHost value={titleHost}>
          <SettingsPageContext value={{ caps, openSection: open }}>
            <section className={styles.settingsPane} data-settings-pane key={current}>
              <SectionPage />
            </section>
          </SettingsPageContext>
        </SettingsTitleHost>
      </Stack>
    </Group>
  )
}
