import { useState } from 'react'
import { CalendarClock } from 'lucide-react'
import { EmptyState, Stack, Text } from '@mantine/core'
import { ErrorBanner, ListSection, SearchInput, Skeleton } from '@app/components/ui'
import { QuarterSelect } from '@app/features/courses/QuarterSelect'
import { t } from '@app/i18n'
import type { TermId } from '@app/lib/model'
import { CourseCards } from './CourseCards'
import { CourseDetails } from './CourseDetails'
import { Workspace } from './ExamList'
import { useExamIndex, type ExamIndexProps, type ExamIndexState } from './use-exam-index'

/** The page's one list: a card per course of a quarter, with when its exam is
 * and how many past papers it has. Those with an exam to come lead; those with
 * neither wait behind one line. A search also finds published exams not linked
 * to a course, and subjects on ScienceTokyoExam. Right: the chosen course. */
export function ExamIndex(props: ExamIndexProps) {
  const index = useExamIndex(props)
  const { schedule } = index
  return (
    <Workspace
      place="exams"
      webUrl={index.selectedPapers?.page?.webUrl}
      top={
        <Stack gap="space3">
          <QuarterSelect
            value={index.shownTerm}
            terms={schedule?.allTerms.length ? schedule.allTerms : [props.term]}
            onChange={(value) => index.showTerm(value as TermId)}
          />
          <SearchInput
            aria-label={t('common.filter')}
            placeholder={t(props.connected ? 'examShare.searchAll' : 'lectures.filter')}
            value={index.query}
            onChange={index.setQuery}
          />
        </Stack>
      }
      list={<IndexSections index={index} />}
      detail={<CourseDetails index={index} />}
    />
  )
}

interface IndexSectionsProps {
  index: ExamIndexState
}

function IndexSections({ index }: IndexSectionsProps) {
  const [showHidden, setShowHidden] = useState(false)
  const { needle, nothing, searching, hidden } = index
  if (!index.schedule)
    return index.error ? (
      <ErrorBanner onRetry={index.retry}>{index.error}</ErrorBanner>
    ) : (
      <Skeleton count={3} />
    )

  return (
    <>
      {nothing && !searching && (
        <EmptyState
          size="sm"
          icon={<CalendarClock />}
          description={t(
            needle ? 'lectures.noMatchingExams' : 'examShare.noCurrentCourses'
          )}
        />
      )}
      <CourseCards index={index} cards={index.cards} />
      {hidden.length > 0 && (
        <ListSection
          heading={t('examShare.autoHidden')}
          open={showHidden}
          onToggle={() => setShowHidden(!showHidden)}
        >
          <CourseCards index={index} cards={hidden} />
        </ListSection>
      )}
      {needle && index.connected && (searching || !nothing) && (
        <FoundSubjects index={index} />
      )}
    </>
  )
}

/** What a search finds on ScienceTokyoExam. */
function FoundSubjects({ index }: IndexSectionsProps) {
  const { subjects, searching } = index
  return (
    <ListSection heading={t('examShare.title')}>
      <CourseCards index={index} cards={subjects} />
      {searching && <Skeleton count={2} />}
      {!searching && !subjects.length && (
        <Text size="sm" c="muted" px="space6" py="space4">
          {t('examShare.noSubjects')}
        </Text>
      )}
    </ListSection>
  )
}
