import { useState, type ReactNode } from 'react'
import { EmptyState } from '@mantine/core'
import { t } from '@app/i18n'
import { ListSection } from '@app/components/ui'
import type { Assignment } from '@app/lib/model'
import type { AssignmentGroups } from '@app/generated/persistence'

interface AssignmentGroupListProps {
  groups: AssignmentGroups | undefined
  assignments: ReadonlyMap<string, Assignment>
  row: (assignment: Assignment) => ReactNode
  /** Shown under a folded "Hidden" toggle. */
  hiddenRow: (assignment: Assignment) => ReactNode
  matches?: (assignment: Assignment) => boolean
  pastLabel: string
  empty: string
}

/**
 * Core's assignment groups in their fixed order. Pages supply the row; older
 * past work and hidden work stay folded until asked.
 */
export function AssignmentGroupList({
  groups,
  assignments,
  row,
  hiddenRow,
  matches = () => true,
  pastLabel,
  empty,
}: AssignmentGroupListProps) {
  const [showEarlier, setShowEarlier] = useState(false)
  const [showHidden, setShowHidden] = useState(false)
  const list = (ids: string[] | undefined) =>
    (ids ?? []).flatMap((id) => {
      const assignment = assignments.get(id)
      return assignment && matches(assignment) ? [assignment] : []
    })
  // Nearest first, then what has no date or is over.
  const open = [
    { name: 'pinned', label: t('common.pinned'), items: list(groups?.pinnedIds) },
    { name: 'today', label: t('common.today'), items: list(groups?.dueTodayIds) },
    {
      name: 'tomorrow',
      label: t('common.tomorrow'),
      items: list(groups?.dueTomorrowIds),
    },
    {
      name: 'thisWeek',
      label: t('common.thisWeek'),
      items: list(groups?.dueThisWeekIds),
    },
    {
      name: 'nextWeek',
      label: t('common.nextWeek'),
      items: list(groups?.dueNextWeekIds),
    },
    { name: 'later', label: t('common.later'), items: list(groups?.laterIds) },
    { name: 'undated', label: t('common.noDeadline'), items: list(groups?.undatedIds) },
    { name: 'past', label: pastLabel, items: list(groups?.pastRecentIds) },
  ].filter(({ items }) => items.length > 0)
  const earlier = list(groups?.pastEarlierIds)
  const hidden = list(groups?.hiddenIds)
  return (
    <>
      {!open.length && !earlier.length && <EmptyState size="sm" description={empty} />}
      {open.map(({ name, label, items }) => (
        <ListSection key={name} heading={`${label} · ${items.length}`}>
          {items.map(row)}
        </ListSection>
      ))}
      {earlier.length > 0 && (
        <ListSection
          heading={
            showEarlier
              ? t('common.showLess')
              : t('assignments.showCountEarlier', { count: earlier.length })
          }
          open={showEarlier}
          onToggle={() => setShowEarlier((value) => !value)}
        >
          {earlier.map(row)}
        </ListSection>
      )}
      {hidden.length > 0 && (
        <ListSection
          heading={`${t('assignments.hiddenAssignments')} · ${hidden.length}`}
          open={showHidden}
          onToggle={() => setShowHidden((value) => !value)}
        >
          {hidden.map(hiddenRow)}
        </ListSection>
      )}
    </>
  )
}
