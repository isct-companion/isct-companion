import { Group, Pill, Text } from '@mantine/core'
import { RemovablePill } from '@app/components/ui'
import { t } from '@app/i18n'
import { LOCAL_TYPES, type Condition } from '@app/lib/course-query'
import { conditionName, conditionTag } from './finder-text'

/** What a condition is about, by its pill's colour; the rest take the accent. */
const TONE: Partial<Record<Condition['type'], 'ok' | 'warn' | 'ink'>> = {
  mark: 'warn',
  group: 'warn',
  quarter: 'ink',
  text: 'ink',
  free: 'ok',
  format: 'ok',
  lang: 'ok',
  kind: 'ok',
  dept: 'ok',
  level: 'ok',
  credits: 'ok',
}

interface ConditionPillsProps {
  /** Conditions of one kind, any of which a course may meet. */
  factors: Condition[][]
  /** The keys committed here, not yet read by Core. */
  pending: string[]
  remove: (key: string) => void
}

export function ConditionPills({ factors, pending, remove }: ConditionPillsProps) {
  return (
    <>
      {factors.map((alternatives) =>
        alternatives.map((condition, index) => (
          <Group key={condition.key} component="span" gap="space1" wrap="nowrap">
            {index > 0 && (
              <Text component="span" size="xs" c="muted">
                /
              </Text>
            )}
            <ConditionPill condition={condition} remove={() => remove(condition.key)} />
          </Group>
        ))
      )}
      {pending.map((key) => (
        <Pill
          key={key}
          data-condition
          aria-busy
          c="accent"
          bd="1px solid var(--accent-soft)"
          opacity={0.7}
          style={{ background: 'none' }}
        >
          {key}
        </Pill>
      ))}
    </>
  )
}

interface ConditionPillProps {
  condition: Condition
  remove: () => void
}

function ConditionPill({ condition, remove }: ConditionPillProps) {
  const { type, exclude } = condition
  const name = conditionName(condition)
  const tag = conditionTag(condition)
  const tone = exclude ? 'danger' : (TONE[type] ?? 'accent')
  return (
    <RemovablePill
      data-condition
      c={tone}
      style={{ background: `var(--mantine-color-${tone}-light)` }}
      ff={type === 'code' && !exclude ? 'monospace' : undefined}
      removeLabel={`${t('common.remove')} ${name}`}
      onRemove={remove}
    >
      {tag && (
        <Text component="span" size="xs" fw={500} opacity={0.75}>
          {tag}{' '}
        </Text>
      )}
      {name}
      {LOCAL_TYPES.has(type) && !exclude && (
        <Text
          component="span"
          fz="calc(var(--type-tick-size) * var(--text))"
          px="space1"
          bdrs="xs"
          opacity={0.8}
          style={{ background: 'var(--surface)' }}
        >
          {t('courses.finder.local')}
        </Text>
      )}
    </RemovablePill>
  )
}
