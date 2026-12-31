import { Button, Group, Stack, Text } from '@mantine/core'
import { t } from '@app/i18n'

interface ConflictActionsProps {
  busy: boolean
  onKeep: () => void
  onFollow: () => void
}

/** The two ways to settle a value the school and the person both changed. */
export const ConflictActions = ({ busy, onKeep, onFollow }: ConflictActionsProps) => (
  <Group gap="space4">
    <Button variant="light" disabled={busy} onClick={onFollow}>
      {t('exam.usePublished')}
    </Button>
    <Button variant="subtle" disabled={busy} onClick={onKeep}>
      {t('exam.keepMine')}
    </Button>
  </Group>
)

interface ConflictChoiceProps extends ConflictActionsProps {
  label: string
  mine: string
  published: string
}

/** The person's value beside the published one, and its buttons. What holds
 * this saves the choice, and is `busy` as a whole meanwhile. */
export function ConflictChoice({
  label,
  mine,
  published,
  ...actions
}: ConflictChoiceProps) {
  return (
    <Stack gap="space3">
      <Text fw={600}>{label}</Text>
      <Text size="sm">{t('exam.yourEditValue', { value: mine })}</Text>
      <Text size="sm">{t('sessionReview.now', { value: published })}</Text>
      <ConflictActions {...actions} />
    </Stack>
  )
}
