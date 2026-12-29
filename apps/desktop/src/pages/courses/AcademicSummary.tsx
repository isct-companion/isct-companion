import {
  Button,
  Group,
  Popover,
  Stack,
  Table,
  Text,
  Title,
  VisuallyHidden,
} from '@mantine/core'
import { ChevronDown } from 'lucide-react'
import { useState } from 'react'
import { useRecords } from '@app/api/records'
import { refresh } from '@app/api/sync-intents'
import { SyncRing, progressLabel } from '@app/components/PullRing'
import { Notice } from '@app/components/ui'
import { useOpenPage } from '@app/features/navigation'
import type { SchoolPageAvailability } from '@app/generated/persistence'
import i18n, { intlLocale, t, type MessageKey } from '@app/i18n'
import { formatTimestamp } from '@app/lib/civil-date'
import type { GpaSummary } from '@app/lib/model'
import { useSharedRecords } from '@app/stores/shared-records'
import { useSyncProgress } from '@app/stores/sync'
import { usePlanner } from './use-planner'

const KYOMU_GPA =
  'https://kyomu0.gakumu.titech.ac.jp/Titech/Student/%E6%88%90%E7%B8%BE%E9%96%B2%E8%A6%A7/PID2_7.aspx'

const SCOPES: { scope: GpaSummary['scope']; label: MessageKey }[] = [
  { scope: 'all', label: 'courses.all' },
  { scope: 'liberal-arts', label: 'courses.liberalArts' },
  { scope: 'major', label: 'courses.major' },
]
const fixed = (value: number | undefined, digits: number) =>
  value === undefined ? '—' : value.toFixed(digits)

/** Credits and GPA behind a button: grades are rendered only once asked for. */
export function AcademicSummary() {
  const [opened, setOpened] = useState(false)
  // Read apart from the shared records: a sync marks a page read every few
  // seconds, which must not read every course again.
  const availability = useRecords(['pageAvailability'])?.pageAvailability['kyomu:gpa']
  return (
    <Popover
      position="bottom-end"
      width={300}
      opened={opened}
      onChange={setOpened}
      trapFocus
    >
      <Popover.Target>
        <Button
          variant="subtle"
          rightSection={<ChevronDown size={14} aria-hidden />}
          onClick={() => setOpened((value) => !value)}
        >
          {t('courses.academicSummary')}
        </Button>
      </Popover.Target>
      {/* Focus goes to the panel, not its first control, so nothing is
          pressed by accident. */}
      <Popover.Dropdown p="space7" data-autofocus>
        {opened && <Summary availability={availability} />}
      </Popover.Dropdown>
    </Popover>
  )
}

/** When the figures shown were read, or that they were not. */
const readText = (all?: GpaSummary, availability?: SchoolPageAvailability) => {
  const format = (at: string) => formatTimestamp(at, intlLocale(i18n.language))
  if (availability?.state === 'unavailable') {
    const { checkedAt } = availability
    if (!all) return `${t('courses.checked')}: ${format(checkedAt) ?? checkedAt}`
    const read = format(all.fetchedAt) ?? t('courses.notFetchedYet')
    return `${t('courses.previousFetch')}: ${read}`
  }
  // The row keeps the time its content last changed; the page's own check
  // says when it was last read.
  const at = all && format(availability?.checkedAt ?? all.fetchedAt)
  return at ?? t('courses.notFetchedYet')
}

interface SummaryProps {
  availability?: SchoolPageAvailability
}

function Summary({ availability }: SummaryProps) {
  const { overview } = usePlanner()
  const { gpaSummary } = useSharedRecords()
  const { openWeb } = useOpenPage()
  const progress = useSyncProgress(['kyomu'])
  const all = gpaSummary.find((item) => item.scope === 'all')
  const unavailable = availability?.state === 'unavailable'
  return (
    <Stack component="section" gap="space6" aria-label={t('courses.academicSummary')}>
      <Title order={2} size="h3">
        {t('courses.academicSummary')}
      </Title>
      <Group justify="space-between" align="baseline">
        <Text size="sm" c="muted">
          {t('courses.thisQuarter')}
        </Text>
        <Text size="xl" fw={700}>
          {overview.termCredits}{' '}
          <Text component="span" size="xs" c="muted">
            {t('common.creditsUnit')}
          </Text>
        </Text>
      </Group>
      <Text size="xs" c="muted">
        {t('courses.creditsForMultiQuarterCourses')}
      </Text>
      {unavailable && (
        <Notice tone="neutral">
          <Text inherit fw={600}>
            {t('courses.thisGPAPageIsNot')}
          </Text>
          <Text size="xs" c="muted">
            {all ? t('courses.theValuesBelowWereRetained') : availability.message}
          </Text>
        </Notice>
      )}
      {(!unavailable || all) && <GradeTable summaries={gpaSummary} />}
      <Text size="xs" c="muted">
        {readText(all, availability)}
      </Text>
      <Group component="footer" justify="space-between" gap="space4">
        <Button
          size="compact-xs"
          variant="subtle"
          onClick={() => openWeb(KYOMU_GPA, 'timetable')}
        >
          {t('syncStatus.source.kyomu')} ›
        </Button>
        <Button
          size="compact-xs"
          variant="light"
          disabled={progress !== null}
          leftSection={progress && <SyncRing progress={progress} size={14} />}
          onClick={() => refresh({ kind: 'site', site: 'kyomu' })}
        >
          {progress ? progressLabel(progress) : t('courses.refresh')}
        </Button>
      </Group>
    </Stack>
  )
}

interface GradeTableProps {
  summaries: GpaSummary[]
}

function GradeTable({ summaries }: GradeTableProps) {
  const rows = SCOPES.map(({ scope, label }) => ({
    scope,
    label,
    grades: summaries.find((item) => item.scope === scope),
  }))
  return (
    <Table fz="xs" horizontalSpacing="space1" tabularNums>
      <caption>
        <VisuallyHidden>{t('courses.gradesFromWeb')}</VisuallyHidden>
      </caption>
      <Table.Thead>
        <Table.Tr>
          <Table.Th scope="col">{t('courses.scope')}</Table.Th>
          <Table.Th scope="col" ta="right">
            GPA
          </Table.Th>
          <Table.Th scope="col" ta="right" title={t('courses.gradePointTotalHint')}>
            {t('courses.gradePointTotal')}
          </Table.Th>
          <Table.Th scope="col" ta="right">
            {t('courses.earned')}
          </Table.Th>
        </Table.Tr>
      </Table.Thead>
      <Table.Tbody>
        {rows.map(({ scope, label, grades }) => (
          <Table.Tr key={scope}>
            <Table.Th scope="row">{t(label)}</Table.Th>
            <Table.Td ta="right">{fixed(grades?.gpa, 2)}</Table.Td>
            <Table.Td ta="right">{fixed(grades?.gpt, 2)}</Table.Td>
            <Table.Td ta="right">{grades?.earnedCredits ?? '—'}</Table.Td>
          </Table.Tr>
        ))}
      </Table.Tbody>
    </Table>
  )
}
