import { Select } from '@mantine/core'
import { t } from '@app/i18n'

interface QuarterSelectProps {
  value: string
  terms: readonly string[]
  all?: boolean
  onChange: (value: string) => void
}

/** A list's quarter, grouped by year; `all` adds every quarter together. */
export function QuarterSelect({
  value,
  terms,
  all = false,
  onChange,
}: QuarterSelectProps) {
  const years = [...new Set(terms.map((term) => term.slice(0, 4)))]
  const groups = years.map((year) => ({
    group: year,
    items: terms
      .filter((term) => term.startsWith(`${year}-`))
      .map((term) => ({ value: term, label: term.replace('-', ' ') })),
  }))
  return (
    <Select
      wrapperProps={{ 'data-quarter-select': true }}
      flex="none"
      pl="space5"
      styles={{ input: { fontVariantNumeric: 'tabular-nums' } }}
      variant="unstyled"
      fw={600}
      aria-label={t('common.quarter')}
      value={value}
      onChange={(value) => value !== null && onChange(value)}
      data={[
        ...(all ? [{ value: 'all', label: t('lectures.allQuarters') }] : []),
        ...groups,
      ]}
    />
  )
}
