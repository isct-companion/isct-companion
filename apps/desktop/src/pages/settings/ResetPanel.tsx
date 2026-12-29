import type { ReactNode } from 'react'
import { useQuery } from '@tanstack/react-query'
import { List, Paper, Stack, Text } from '@mantine/core'
import { invoke } from '@app/api/native-error'
import { deviceClient } from '@app/api/device-client'
import { FormActions } from '@app/components/ui'
import type { ResetReport, ResetScope } from '@app/generated/persistence'
import { intlLocale, t, type MessageKey } from '@app/i18n'
import { useSettings } from '@app/stores/settings'
import styles from './settings.module.scss'

/** What a reset deletes or keeps. */
export const RESET_ITEMS = {
  schoolData: 'settings.reset.item.schoolData',
  catalog: 'settings.reset.item.catalog',
  references: 'settings.reset.item.references',
  syncRecords: 'settings.reset.item.syncRecords',
  lmsToken: 'settings.reset.item.lmsToken',
  webSession: 'settings.reset.item.webSession',
  downloads: 'settings.reset.item.downloads',
  userData: 'settings.reset.item.userData',
  settings: 'settings.reset.item.settings',
  logins: 'settings.reset.item.logins',
  notes: 'settings.reset.item.notes',
  courseFolder: 'settings.reset.item.courseFolder',
  cloud: 'settings.reset.item.cloud',
  logs: 'settings.reset.item.logs',
} satisfies Record<string, MessageKey>
export type ResetItem = keyof typeof RESET_ITEMS

/** What every reset deletes. */
export const SCHOOL_CACHES: ResetItem[] = [
  'schoolData',
  'catalog',
  'references',
  'syncRecords',
  'lmsToken',
]

const SIZE_UNITS = [
  { unit: 'gigabyte', bytes: 1e9 },
  { unit: 'megabyte', bytes: 1e6 },
  { unit: 'kilobyte', bytes: 1e3 },
]

const formatSize = (size: number, locale: string) => {
  const { unit, bytes } =
    SIZE_UNITS.find(({ bytes }) => size >= bytes) ?? SIZE_UNITS[SIZE_UNITS.length - 1]
  return new Intl.NumberFormat(intlLocale(locale), {
    style: 'unit',
    unit,
    maximumFractionDigits: 1,
  }).format(size / bytes)
}

/** About how much space `scope` frees, asked again each time a panel opens. */
function useFreedSpace(scope: ResetScope) {
  const { locale } = useSettings()
  const { data, isError } = useQuery(
    {
      queryKey: ['resetPreview', scope],
      queryFn: () => invoke<ResetReport>('reset_preview', { scope }),
      staleTime: 0,
      gcTime: 0,
    },
    deviceClient
  )
  if (data) return formatSize(data.freedBytes, locale)
  return isError ? '–' : t('settings.reset.estimating')
}

interface ItemsProps {
  title: MessageKey
  items: ResetItem[]
}

function Items({ title, items }: ItemsProps) {
  return (
    <div>
      <Text size="sm" fw={600}>
        {t(title)}
      </Text>
      <List size="sm">
        {items.map((item) => (
          <List.Item key={item}>{t(RESET_ITEMS[item])}</List.Item>
        ))}
      </List>
    </div>
  )
}

interface ResetPanelProps {
  title: MessageKey
  deletes: ResetItem[]
  keeps: ResetItem[]
  /** The reset whose freed space is shown. */
  estimate: ResetScope
  submit: MessageKey
  submitDisabled?: boolean
  resetting: boolean
  onSubmit: () => void
  onCancel: () => void
  /** The reset's own choices. */
  children: ReactNode
}

/** What a reset would do, for the person to confirm. */
export function ResetPanel({
  title,
  deletes,
  keeps,
  estimate,
  submit,
  submitDisabled,
  resetting,
  onSubmit,
  onCancel,
  children,
}: ResetPanelProps) {
  const freed = useFreedSpace(estimate)
  return (
    <Paper
      withBorder
      className={styles.panel}
      p="space6"
      mt="space3"
      mb="space5"
      role="group"
      aria-label={t(title)}
    >
      <Stack gap="space5">
        <Items title="settings.reset.deletes" items={deletes} />
        <Items title="settings.reset.keeps" items={keeps} />
        <Text size="sm">
          <Text component="span" inherit fw={600}>
            {t('settings.reset.freed')}
          </Text>{' '}
          <span>{freed}</span>
        </Text>
        {children}
        {/* Not a `form`, so that Enter in a checkbox never resets. */}
        <FormActions
          busy={resetting}
          onCancel={onCancel}
          submit={t(resetting ? 'settings.reset.resetting' : submit)}
          submitProps={{
            type: 'button',
            color: 'danger',
            disabled: submitDisabled,
            onClick: onSubmit,
          }}
        />
      </Stack>
    </Paper>
  )
}
