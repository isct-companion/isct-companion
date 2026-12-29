import { EmptyState, NavLink, Stack, Text } from '@mantine/core'
import { Search } from 'lucide-react'
import { TitleRow } from '@app/components/TitleRow'
import { SearchInput } from '@app/components/ui'
import { english, t, type MessageKey } from '@app/i18n'
import type { Section } from '@app/lib/route-contract'
import {
  SETTING_ENTRIES,
  sectionLabel,
  sectionParent,
  sectionSupported,
  visibleSections,
  type SectionContext,
  type SectionTier,
} from './registry'
import styles from './settings.module.scss'

interface SearchResult {
  section: Section
  /** The row on that page; absent for the page itself. */
  id?: string
  title: MessageKey
}

const MAX_RESULTS = 12

/** A label as people may type it: in English or in the language shown. */
const bothLanguages = (key: MessageKey) => `${english(key)} ${t(key)}`

const searchSettings = (query: string, context: SectionContext): SearchResult[] => {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean)
  if (!words.length) return []
  const matches = (...texts: string[]) => {
    const haystack = texts.join(' ').toLowerCase()
    return words.every((word) => haystack.includes(word))
  }
  const pages = visibleSections(context)
    .filter(({ label }) => matches(bothLanguages(label)))
    .map(({ id, label }) => ({ section: id, title: label }))
  const settings = SETTING_ENTRIES.filter(
    ({ section, title, terms = '', available }) =>
      sectionSupported(section, context) &&
      (available?.() ?? true) &&
      matches(bothLanguages(title), bothLanguages(sectionLabel(section)), terms)
  ).map(({ section, id, title }) => ({ section, id, title }))
  return [...pages, ...settings].slice(0, MAX_RESULTS)
}

interface SettingsNavProps {
  current: Section
  context: SectionContext
  query: string
  setQuery: (query: string) => void
  open: (section: Section, id?: string) => void
}

/** The column beside the page: the search field over the sections, or over
 * what it found. */
export function SettingsNav({
  current,
  context,
  query,
  setQuery,
  open,
}: SettingsNavProps) {
  const sections = visibleSections(context)
  const results = searchSettings(query, context)

  const openFirstResult = () => {
    const [first] = results
    if (first) open(first.section, first.id)
  }

  const sectionLinks = (tier: SectionTier) =>
    sections
      .filter((item) => item.tier === tier)
      .map((item) => (
        <NavLink
          key={item.id}
          component="button"
          active={sectionParent(current) === item.id}
          aria-current={current === item.id ? 'page' : undefined}
          label={t(item.label)}
          leftSection={<item.icon size={16} aria-hidden />}
          onClick={() => open(item.id)}
        />
      ))

  return (
    <Stack gap={0} mih={0} className={styles.settingsNavColumn}>
      <TitleRow nav>
        <h1>{t('common.settings')}</h1>
      </TitleRow>
      <Stack
        component="nav"
        gap="space7"
        flex={1}
        mih={0}
        px="space3"
        py="space4"
        aria-label={t('settings.main.settingsSections')}
      >
        <SearchInput
          value={query}
          placeholder={t('settings.main.searchSettings')}
          aria-label={t('settings.main.searchSettings')}
          onChange={setQuery}
          onKeyDown={(event) => {
            if (event.key === 'Enter') openFirstResult()
          }}
        />
        {query.trim() ? (
          <Stack gap="space1" className={styles.settingsNavList} role="list">
            {results.length === 0 && (
              <EmptyState
                size="sm"
                icon={<Search />}
                description={t('settings.main.noMatchingSettings')}
              />
            )}
            {results.map((result) => (
              <NavLink
                key={`${result.section}:${result.id ?? ''}`}
                component="button"
                role="listitem"
                label={t(result.title)}
                description={result.id && t(sectionLabel(result.section))}
                onClick={() => open(result.section, result.id)}
              />
            ))}
          </Stack>
        ) : (
          <Stack gap="space1" className={styles.settingsNavList}>
            {sectionLinks('basic')}
            <Text size="sm" fw={600} c="muted" px="space6" mt="space8" mb="space1">
              {t('settings.main.advanced')}
            </Text>
            {sectionLinks('advanced')}
          </Stack>
        )}
      </Stack>
    </Stack>
  )
}
