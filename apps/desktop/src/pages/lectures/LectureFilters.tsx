import { SegmentedControl, Stack } from '@mantine/core'
import { SearchInput } from '@app/components/ui'
import { QuarterSelect } from '@app/features/courses/QuarterSelect'
import { t } from '@app/i18n'
import type { TermId } from '@app/lib/model'
import type { LectureListState, LectureMode } from './use-lecture-list'

interface LectureFiltersProps {
  list: LectureListState
}

/** The quarter, what of it to list, and the search in it. */
export function LectureFilters({ list }: LectureFiltersProps) {
  return (
    <Stack gap={0} px="space3">
      <QuarterSelect
        value={list.shownTerm ?? 'all'}
        terms={list.terms}
        all={list.mode === 'assignments'}
        onChange={(value) => list.changeTerm(value === 'all' ? null : (value as TermId))}
      />
      <SegmentedControl
        data-lecture-mode
        fullWidth
        size="xs"
        my="space3"
        aria-label={t('lectures.show')}
        value={list.mode}
        onChange={(mode) => list.changeMode(mode as LectureMode)}
        data={[
          { value: 'lectures', label: t('common.lectures') },
          { value: 'assignments', label: t('common.assignments') },
        ]}
      />
      <SearchInput
        mb="space4"
        aria-label={t('common.filter')}
        placeholder={t('lectures.filter')}
        value={list.query}
        onChange={list.setQuery}
      />
    </Stack>
  )
}
