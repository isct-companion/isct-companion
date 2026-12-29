import { Card, Group, Text, Title } from '@mantine/core'
import type { LucideIcon } from 'lucide-react'
import type { ReactNode } from 'react'
import { t, type MessageKey } from '@app/i18n'

/** How the tool stands, as the colour of its status line (never a badge):
 * ok when it works, warn when the person has something to do, danger when
 * it failed; none for a neutral state. */
export type ToolTone = 'ok' | 'accent' | 'warn' | 'danger'

interface ToolCardProps {
  icon: LucideIcon
  title: MessageKey
  /** Beside the title: what a curious reader can look up, on hover. */
  info?: ReactNode
  status?: ReactNode
  tone?: ToolTone
  note?: ReactNode
  actions?: ReactNode
  children?: ReactNode
}

/** One tool: what it is, how it stands now and what can be done about it. */
export function ToolCard({
  icon: Icon,
  title,
  info,
  status,
  tone,
  note,
  actions,
  children,
}: ToolCardProps) {
  return (
    <Card component="article">
      <Group gap="space4" wrap="nowrap" mb="space4">
        <Icon size={18} color="var(--muted)" aria-hidden />
        <Title order={3}>{t(title)}</Title>
        {info}
      </Group>
      {status && <Text c={tone}>{status}</Text>}
      {note && (
        <Text size="xs" c="muted" mt="space4">
          {note}
        </Text>
      )}
      {children}
      {/* On one line across the row of cards, however long the text is. */}
      <Group gap="space4" justify="flex-end" mt="auto" pt="space5">
        {actions}
      </Group>
    </Card>
  )
}
