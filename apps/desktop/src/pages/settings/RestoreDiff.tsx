import { Group, Stack, Text, Title } from '@mantine/core'
import { Fragment, type ReactNode } from 'react'
import { useSettings } from '@app/stores/settings'
import type {
  RestoreEffect,
  RestoreField,
  RestorePreview,
  RestoreText,
} from '@app/generated/persistence'
import type { BadgeColor } from '@app/components/ui'
import { t, type MessageKey } from '@app/i18n'
import { formatDay } from '@app/lib/civil-date'

/** The sign before an item, as a diff marks its lines. */
const SIGNS: Record<RestoreEffect, { sign: string; color: BadgeColor }> = {
  returned: { sign: '+', color: 'ok' },
  changed: { sign: '~', color: 'accent' },
  removed: { sign: '−', color: 'danger' },
}

interface RestoreDiffProps {
  preview: RestorePreview
}

/** What restoring a version changes, as a diff: what comes back, what reads
 * differently and what goes. Core names every item and value. */
export function RestoreDiff({ preview }: RestoreDiffProps) {
  const { locale } = useSettings()
  const show = (value: RestoreText): ReactNode => {
    switch (value.kind) {
      case 'text':
        return value.text
      case 'label':
        return t(value.key as MessageKey)
      case 'date':
        return formatDay(value.date, locale)
      case 'color':
        return <span style={{ color: value.color }}>●</span>
    }
  }
  const side = (words: RestoreText[]) =>
    words.length
      ? words.map((word, index) => (
          <Fragment key={index}>
            {index > 0 && ' '}
            {show(word)}
          </Fragment>
        ))
      : t('restorePreview.default')
  const field = ({ name, before, after }: RestoreField, index: number) => {
    const values = before.length > 0 || after.length > 0
    if (!name && !values) return null
    return (
      <div key={index}>
        {name && show(name)}
        {values && (
          <>
            {name && ' '}
            <Text component="del" inherit c="muted" td="line-through">
              {side(before)}
            </Text>
            {' → '}
            <Text component="ins" inherit>
              {side(after)}
            </Text>
          </>
        )}
      </div>
    )
  }
  return (
    <Stack gap="space4" fz="xs">
      <Stack gap="space4" mah="50vh" style={{ overflow: 'auto' }}>
        {preview.changes.sections.map(({ effect, title, items }) => (
          <section key={effect}>
            <Title order={3} size="h4" c="muted" mb="space2">
              {show(title)}
            </Title>
            <Stack component="ul" gap="space3">
              {items.map((item, index) => (
                <Group
                  component="li"
                  key={index}
                  gap="space2"
                  align="flex-start"
                  wrap="nowrap"
                >
                  <Text inherit fw={600} c={SIGNS[effect].color} aria-hidden>
                    {SIGNS[effect].sign}
                  </Text>
                  <div>
                    <Text component="span" inherit fw={600} me="space3">
                      {show(item.name)}
                    </Text>
                    <Text component="span" inherit c="muted">
                      {show(item.category)}
                      {item.detail && <> · {show(item.detail)}</>}
                    </Text>
                    {item.fields.map(field)}
                  </div>
                </Group>
              ))}
            </Stack>
          </section>
        ))}
      </Stack>
      <Text size="sm" c="muted">
        {t('restorePreview.everyDevice')}
      </Text>
      {preview.unsaved && (
        <Text size="sm" c="danger">
          {t('settings.backup.restoreIsFinal')}
        </Text>
      )}
    </Stack>
  )
}
