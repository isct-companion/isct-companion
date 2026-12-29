import { Box, CloseButton, Group, Stack, Text } from '@mantine/core'
import { runsFor } from '@app/api/sync'
import type { FinderPage } from '@app/api/finder-query'
import type { WorkspaceOverview } from '@app/api/core-query'
import { t } from '@app/i18n'
import { useSync } from '@app/stores/sync'
import { AcademicSummary } from './AcademicSummary'
import { FinderResults, type CatalogState } from './FinderResults'
import { FinderSearch } from './FinderSearch'
import { QuarterRoster } from './QuarterRoster'
import { useFinderSelection } from './use-finder-selection'
import { usePlanner } from './use-planner'
import styles from './courses.module.scss'

/** Core's planner downloads the year's catalog from Isct-Data, which needs no
 * school account; the finder reads it again when it lands. */
function useCatalog(year: number, page: FinderPage | undefined): CatalogState {
  const runs = runsFor(useSync(), ['reference'], String(year))
  const downloading = runs.some((run) => !run.failure && !run.held)
  return {
    year,
    empty: !page?.stored,
    // Only an empty year waits on the download; a stored catalog stays usable
    // while Core renews it.
    firstDownload: downloading && !page?.stored,
    held: runs.find((run) => run.held)?.held ?? undefined,
  }
}

const quarterSummary = ({ courses, termCredits, declaredCredits }: WorkspaceOverview) => {
  const count = t('courses.finder.countCourses', { count: courses.length })
  // The school counts only what is registered with it, which the courses
  // listed can exceed.
  const credits =
    declaredCredits === termCredits ? 'courses.registeredCredits' : 'courses.creditTotal'
  return `${count} · ${t(credits, { count: termCredits })}`
}

const catalogSummary = (catalog: CatalogState, page: FinderPage | undefined) => {
  if (catalog.firstDownload)
    return t('courses.downloadingTheYearCourseCatalog', { year: catalog.year })
  if (!page) return t('common.loading')
  return t('courses.finder.catalogCount', { count: page.stored })
}

/** The quarter's courses, or the course search over them. */
export function CourseFinder() {
  const { term, year, overview, finder, searching, closeSearch } = usePlanner()
  const selection = useFinderSelection(finder)
  const catalog = useCatalog(year, searching ? finder.page : undefined)
  return (
    <aside className={styles.courseFinder}>
      <Group component="header" variant="bar" wrap="nowrap">
        <Stack gap={0} flex={1} miw={0}>
          <Text fw={600}>
            {searching ? t('courses.findCourses') : term.replace('-', ' ')}
          </Text>
          <Text size="xs" c="muted" truncate>
            {searching ? catalogSummary(catalog, finder.page) : quarterSummary(overview)}
          </Text>
        </Stack>
        {searching ? (
          <CloseButton aria-label={t('common.close')} onClick={closeSearch} />
        ) : (
          <AcademicSummary />
        )}
      </Group>
      <Box px="space6" pt="space4" pb="space2">
        <FinderSearch selection={selection} />
      </Box>
      {searching ? (
        <FinderResults selection={selection} catalog={catalog} />
      ) : (
        <QuarterRoster />
      )}
    </aside>
  )
}
