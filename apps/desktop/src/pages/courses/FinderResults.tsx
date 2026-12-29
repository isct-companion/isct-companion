import { useVirtualizer } from '@tanstack/react-virtual'
import { Anchor, Box, Button, Center, EmptyState, Group, Text } from '@mantine/core'
import { Eye, EyeOff, Plus, SearchX } from 'lucide-react'
import { useEffect, useEffectEvent, useRef } from 'react'
import { Skeleton } from '@app/components/ui'
import { heldText } from '@app/features/sync/sync-text'
import type { SyncHeld } from '@app/generated/persistence'
import i18n, { t } from '@app/i18n'
import { courseEditors } from '@app/stores/course-editors'
import { FinderRow } from './FinderRow'
import type { FinderSelection } from './use-finder-selection'
import { usePlanner } from './use-planner'
import styles from './courses.module.scss'

const ICON = { size: 14, 'aria-hidden': true } as const

/** What is stored of a year's course catalog, and of its download. */
export interface CatalogState {
  year: number
  empty: boolean
  /** Nothing is stored yet and a download is under way. */
  firstDownload: boolean
  /** Why the download waits. */
  held?: SyncHeld
}

interface FinderResultsProps {
  selection: FinderSelection
  catalog: CatalogState
}

const nothingFound = (
  { year, empty, firstDownload, held }: CatalogState,
  term: string
) => {
  if (firstDownload) return t('courses.downloadingTheYearCourseCatalog', { year })
  if (!empty) return t('courses.finder.noMatchesInQuarter', { quarter: term.slice(5) })
  if (held) return heldText(held, i18n.language)
  return t('courses.noYearCourseCatalogIs', { year })
}

/** What the search found, as many rows as are in view, and what is done with
 * the ones chosen. */
export function FinderResults({ selection, catalog }: FinderResultsProps) {
  const { term, year, finder } = usePlanner()
  const { page, rows, loadMore } = finder
  const total = page?.total ?? 0
  const error = selection.error || finder.error
  const resultsRef = useRef<HTMLDivElement>(null)
  const virtualRows = useVirtualizer({
    count: rows.length,
    getScrollElement: () => resultsRef.current,
    estimateSize: () => 96,
    getItemKey: (index) => rows[index].course.id,
    overscan: 5,
    // React Activity may reveal the list during a lifecycle commit.
    useFlushSync: false,
  })
  const drawn = virtualRows.getVirtualItems()

  // The next page is asked for once the rows drawn (`overscan` past those
  // seen) reach the end. A button offers the same to keyboard users.
  const last = drawn.at(-1)?.index ?? -1
  const reachEnd = useEffectEvent(() => {
    if (last >= 0 && last === rows.length - 1) loadMore()
  })
  useEffect(() => reachEnd(), [last, rows.length, total])
  const conditions = JSON.stringify([year, term, finder.keys, finder.includeIneligible])
  useEffect(() => {
    resultsRef.current?.scrollTo?.({ top: 0 })
  }, [conditions])

  return (
    <>
      <Group gap="space4" px="space6" pb="space3">
        {/* No count until Core has searched: "0 courses" would read as an
            empty catalog. */}
        {page && (
          <Text size="xs" c="muted">
            {t('courses.finder.countCourses', { count: total })}{' '}
            {page.live && `· ${t('courses.finder.contains')} “${page.live}”`}
            {page.duplicates > 0 && ` · ${t('courses.finder.duplicatesMerged')}`}
          </Text>
        )}
        {error && (
          <Text size="sm" c="danger" role="alert">
            {error}
          </Text>
        )}
        <MissingCourse />
      </Group>
      <div
        className={styles.finderResults}
        ref={resultsRef}
        aria-busy={catalog.firstDownload}
      >
        {!page && !selection.error && <Skeleton count={6} />}
        {page && total === 0 && (
          <EmptyState icon={<SearchX />} description={nothingFound(catalog, term)} />
        )}
        <Box pos="relative" h={virtualRows.getTotalSize()}>
          {drawn.map(({ index, start }) => (
            <Group
              key={rows[index].course.id}
              data-index={index}
              ref={virtualRows.measureElement}
              pos="absolute"
              top={0}
              left={0}
              w="100%"
              gap="space3"
              wrap="nowrap"
              px="space6"
              py="space1"
              style={{ transform: `translateY(${start}px)` }}
              className={styles.finderRow}
            >
              <FinderRow row={rows[index]} selection={selection} />
            </Group>
          ))}
        </Box>
        <Center>
          {rows.length < total && (
            <Button variant="subtle" my="space6" onClick={loadMore}>
              {t('courses.loadMoreCourses')}
            </Button>
          )}
        </Center>
      </div>
      <SelectionFoot selection={selection} />
    </>
  )
}

/** What to do about a course the list does not show. */
function MissingCourse() {
  const { term, finder } = usePlanner()
  const { page, includeIneligible, showIneligible } = finder
  return (
    <Group gap={0} ms="auto">
      {(includeIneligible || Boolean(page?.ineligible)) && (
        <Button
          size="compact-xs"
          variant="subtle"
          aria-pressed={includeIneligible}
          leftSection={includeIneligible ? <EyeOff {...ICON} /> : <Eye {...ICON} />}
          onClick={() => showIneligible(!includeIneligible)}
        >
          {includeIneligible
            ? t('courses.hideUnavailableCourses')
            : t('courses.showUnavailableCourses')}
        </Button>
      )}
      <Button
        size="compact-xs"
        variant="subtle"
        leftSection={<Plus {...ICON} />}
        onClick={() => courseEditors.editCourse({ term })}
      >
        {t('courses.addManually')}
      </Button>
    </Group>
  )
}

interface SelectionFootProps {
  selection: FinderSelection
}

function SelectionFoot({ selection }: SelectionFootProps) {
  const { chosen, mutating, clearSelected, addSelected } = selection
  const idle = !chosen.length || mutating
  return (
    <Group component="footer" variant="foot">
      <Text size="sm" c="muted" me="auto">
        <SelectionStatus selection={selection} />
      </Text>
      <Button variant="light" disabled={idle} onClick={clearSelected}>
        {t('common.clear')}
      </Button>
      <Button disabled={idle} onClick={addSelected}>
        {chosen.length
          ? t('courses.addCount', { count: chosen.length })
          : t('common.add')}
      </Button>
    </Group>
  )
}

interface SelectionStatusProps {
  selection: FinderSelection
}

/** What was just added, with its undo, or what is chosen. */
function SelectionStatus({ selection }: SelectionStatusProps) {
  const { lastAdded, chosen, chosenCredits, chosenClashes, mutating, undoLast } =
    selection
  if (lastAdded)
    return (
      <>
        {t('courses.addedCount', { count: lastAdded.length })} ·{' '}
        <Anchor
          component="button"
          type="button"
          disabled={mutating}
          onClick={() => void undoLast()}
        >
          {t('common.undo')}
        </Anchor>
      </>
    )
  if (!chosen.length) return t('courses.nothingSelected')
  return [
    `${chosen.length} ${t('courses.finder.countSelected')}`,
    `${chosenCredits} ${t('common.creditsUnit')}`,
    chosenClashes > 0 && `${chosenClashes} ${t('courses.finder.conflicts')}`,
  ]
    .filter(Boolean)
    .join(' · ')
}
