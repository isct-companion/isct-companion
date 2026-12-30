import { Stack, Text } from '@mantine/core'
import type { HandInIssues, HandInLimits } from '@app/generated/persistence'
import { t } from '@app/i18n'
import { fileSize } from './file-row'

/** The file types an assignment names, as one text; empty when it takes any. */
export const acceptedTypes = ({ fileTypes }: HandInLimits) =>
  fileTypes.filter((entry) => entry && entry !== '*').join(', ')

const describeIssues = (
  { tooMany, tooLarge, wrongType }: HandInIssues,
  limits: HandInLimits
) => {
  const lines: string[] = []
  if (tooMany) lines.push(t('handIn.tooManyFiles', { max: limits.maxFiles }))
  if (tooLarge.length > 0)
    lines.push(
      t('handIn.tooLargeFiles', {
        size: fileSize(limits.maxFileBytes),
        names: tooLarge.join(', '),
      })
    )
  if (wrongType.length > 0)
    lines.push(
      t('handIn.wrongTypeFiles', {
        types: acceptedTypes(limits),
        names: wrongType.join(', '),
      })
    )
  return lines
}

interface HandInIssueListProps {
  issues: HandInIssues
  limits: HandInLimits
}

/** Warns of what the LMS may not take; the files can still be uploaded. */
export function HandInIssueList({ issues, limits }: HandInIssueListProps) {
  const lines = describeIssues(issues, limits)
  if (lines.length === 0) return null
  return (
    <Stack gap="space2" role="status">
      {lines.map((line) => (
        <Text key={line} size="sm" c="warn">
          {line}
        </Text>
      ))}
    </Stack>
  )
}
