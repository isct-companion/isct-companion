import { SegmentedControl } from '@mantine/core'
import { t } from '@app/i18n'
import type { Settings } from '@app/stores/settings'

// Each language in its own script, whatever the app's language is.
const english = { value: 'en', label: 'English' } as const
const japanese = { value: 'ja', label: '日本語' } as const
const chinese = { value: 'zh', label: '中文' } as const

interface AppLanguageChoiceProps {
  value: Settings['locale']
  onChange: (value: Settings['locale']) => void
}

/** The app's own language, for the welcome sheet and Settings. */
export function AppLanguageChoice({ value, onChange }: AppLanguageChoiceProps) {
  return (
    <SegmentedControl
      value={value}
      data={[english, japanese, chinese]}
      onChange={onChange}
    />
  )
}

type ContentLanguage = NonNullable<Settings['contentLanguage']>

interface ContentLanguageChoiceProps {
  value: Settings['contentLanguage']
  onChange: (value: ContentLanguage) => void
}

/** The language of course names and syllabuses; the school writes only
 * English and Japanese. */
export function ContentLanguageChoice({ value, onChange }: ContentLanguageChoiceProps) {
  return (
    <SegmentedControl<ContentLanguage>
      value={value ?? 'auto'}
      data={[{ value: 'auto', label: t('common.automatic') }, english, japanese]}
      onChange={onChange}
    />
  )
}
