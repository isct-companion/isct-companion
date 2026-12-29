import type { CSSProperties } from 'react'
import { Group, Radio, SegmentedControl, Text, TextInput, Tooltip } from '@mantine/core'
import { useEditSettings, useSettings, type Settings } from '@app/stores/settings'
import { t, type MessageKey } from '@app/i18n'
import { Disclosure } from '@app/components/ui'
import { themePreviews } from '@app/generated/design/theme-previews'
import { Row, SettingsGroup, SettingsHeader } from './parts'
import styles from './settings.module.scss'

type ThemeId = NonNullable<Settings['theme']>

const THEME_NAMES: Record<ThemeId, MessageKey> = {
  warm: 'settings.main.warm',
  cool: 'settings.main.cool',
  paper: 'settings.main.paper',
  mist: 'settings.main.mist',
  moss: 'settings.main.moss',
}
const THEMES = Object.keys(THEME_NAMES) as ThemeId[]

const swatchColors = (theme: ThemeId) => {
  const { light, dark } = themePreviews[theme]
  return {
    '--swatch-bg-light': light.bg,
    '--swatch-surface-light': light.surface,
    '--swatch-bg-dark': dark.bg,
    '--swatch-surface-dark': dark.surface,
  } as CSSProperties
}

interface ThemeSwatchesProps {
  value: ThemeId
  onChange: (theme: ThemeId) => void
}

/** Five round swatches; choosing one applies and saves at once. */
function ThemeSwatches({ value, onChange }: ThemeSwatchesProps) {
  return (
    <Radio.Group
      aria-label={t('settings.main.theme')}
      value={value}
      onChange={(next) => onChange(next as ThemeId)}
    >
      <Group gap="space5" wrap="nowrap">
        {/* The five differ only slightly, so the chosen one is also named. */}
        <Text size="sm" c="muted" me="space2" aria-hidden>
          {t(THEME_NAMES[value])}
        </Text>
        {THEMES.map((theme) => (
          <Tooltip key={theme} label={t(THEME_NAMES[theme])}>
            <Radio.Card
              value={theme}
              aria-label={t(THEME_NAMES[theme])}
              className={styles.themeSwatch}
              data-theme-value={theme}
              style={swatchColors(theme)}
            />
          </Tooltip>
        ))}
      </Group>
    </Radio.Group>
  )
}

export function AppearanceSettings() {
  const settings = useSettings()
  const { edit, set } = useEditSettings()

  const setBackground = (background: string) =>
    edit((draft) => {
      if (draft.customization) draft.customization.background = background
    })

  return (
    <>
      <SettingsHeader title="settings.appearance.appearance" />
      <SettingsGroup>
        <Row id="appearance-mode" group title="settings.appearance.lightAndDark">
          <SegmentedControl
            value={settings.appearance}
            data={[
              { value: 'system', label: t('common.automatic') },
              { value: 'light', label: t('settings.appearance.light') },
              { value: 'dark', label: t('settings.appearance.dark') },
            ]}
            onChange={(appearance) => set('appearance', appearance)}
          />
        </Row>
        <Row id="theme" group title="settings.main.theme">
          <ThemeSwatches
            value={settings.theme ?? 'warm'}
            onChange={(theme) => set('theme', theme)}
          />
        </Row>
        <Row id="text-size" group title="common.textSize">
          <SegmentedControl
            value={settings.textSize ?? 'medium'}
            data={[
              { value: 'small', label: t('settings.appearance.small') },
              { value: 'medium', label: t('settings.appearance.medium') },
              { value: 'large', label: t('settings.appearance.large') },
            ]}
            onChange={(textSize) => set('textSize', textSize)}
          />
        </Row>
      </SettingsGroup>
      {/* Settings search opens it to reach a row inside. */}
      <Disclosure
        className={styles.moreOptions}
        label={t('forms.moreOptions')}
        keepMounted
      >
        <Row id="density" group title="settings.appearance.density">
          <SegmentedControl
            value={settings.density}
            data={[
              {
                value: 'comfortable',
                label: t('settings.appearance.comfortable'),
              },
              { value: 'compact', label: t('settings.appearance.compact') },
            ]}
            onChange={(density) => set('density', density)}
          />
        </Row>
        <Row id="background" title="settings.appearance.backgroundImage">
          <TextInput
            value={settings.customization?.background ?? ''}
            placeholder="https://…"
            onChange={(event) => setBackground(event.target.value)}
          />
        </Row>
      </Disclosure>
    </>
  )
}
