import { useState } from 'react'
import { CalendarClock } from 'lucide-react'
import { EmptyState, Stack, Text } from '@mantine/core'
import { ErrorBanner, ListSection, SearchInput, Skeleton } from '@app/components/ui'
import { QuarterSelect } from '@app/features/courses/QuarterSelect'
import type { ExamView, LectureCourse } from '@app/generated/persistence'
import { t } from '@app/i18n'
import type { TermId } from '@app/lib/model'
import { ExamDetails } from './ExamDetails'
import { Workspace } from './ExamList'
import { ExamReader } from './ExamReader'
import { ExamRow, PapersRow } from './ExamRows'
import {
  courseRow,
  examRow,
  subjectRow,
  useExamIndex,
  type ExamIndexProps,
} from './use-exam-index'

/** The page's one list: a quarter's courses, each with its past papers under
 * it. Those with an exam to come lead, its date at the row's end; those known
 * to have no papers wait behind one line. A search also finds published exams
 * not linked to a course, and subjects on ScienceTokyoExam. Right: the chosen
 * exam, or the paper being read. */
export function ExamIndex(props: ExamIndexProps) {
  const index = useExamIndex(props)
  const { schedule, paperShown } = index
  return (
    <Workspace
      place="exams"
      webUrl={index.webUrl}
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
      detail={
        <>
          {paperShown && <ExamReader />}
          <ExamDetails
            exam={index.selected}
            hidden={paperShown}
            entering={index.entering}
            onEntered={index.entered}
            onRemoved={index.deselect}
          />
        </>
      }
    />
  )
}

interface IndexSectionsProps {
  index: ReturnType<typeof useExamIndex>
}

function IndexSections({ index }: IndexSectionsProps) {
  const [showWithout, setShowWithout] = useState(false)
  const { needle, nothing, searching, ended, elsewhere, withoutPapers } = index
  if (!index.schedule)
    return index.error ? (
      <ErrorBanner onRetry={index.retry}>{index.error}</ErrorBanner>
    ) : (
      <Skeleton count={3} />
    )

  const examItem = (exam: ExamView) => (
    <ExamRow
      key={exam.key}
      exam={exam}
      row={index.row(examRow(exam))}
      toggle={index.toggleRow}
      selected={exam.key === index.selected?.key}
      open={() => index.pressExam(exam)}
    />
  )
  const courseItem = (course: LectureCourse) => (
    <PapersRow
      key={course.id}
      row={index.row(courseRow(course.id))}
      toggle={index.toggleRow}
      title={course.title}
      code={course.code || t('examShare.noSubjectCode')}
      detail={course.instructor}
      color={course.color}
    />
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
      {elsewhere && <ElsewhereRow key={elsewhere} index={index} courseId={elsewhere} />}
      {index.upcoming.map(examItem)}
      {index.withPapers.map(courseItem)}
      {index.classes.length > 0 && (
        <ListSection heading={t('lectures.classesInExamWeek')}>
          {index.classes.map(examItem)}
        </ListSection>
      )}
      {ended.length > 0 && (
        <ListSection
          heading={`${t('lectures.endedExams')} · ${ended.length}`}
          open={index.endedOpen}
          onToggle={needle ? undefined : index.toggleEnded}
        >
          {ended.map(examItem)}
        </ListSection>
      )}
      {withoutPapers.length > 0 && (
        <ListSection
          heading={`${t('examShare.withoutPapers')} · ${withoutPapers.length}`}
          open={showWithout}
          onToggle={() => setShowWithout(!showWithout)}
        >
          {withoutPapers.map(courseItem)}
        </ListSection>
      )}
      {needle && index.connected && (searching || !nothing) && (
        <FoundSubjects index={index} />
      )}
    </>
  )
}

/** A course of another quarter, known here only by its papers. */
function ElsewhereRow({ index, courseId }: IndexSectionsProps & { courseId: string }) {
  const row = index.row(courseRow(courseId))
  const subject = row.papers?.page?.subject
  return (
    <PapersRow
      row={row}
      toggle={index.toggleRow}
      title={subject?.name ?? t('common.loading')}
      code={subject?.code}
    />
  )
}

/** What a search finds on ScienceTokyoExam. */
function FoundSubjects({ index }: IndexSectionsProps) {
  const { subjects, searching } = index
  return (
    <ListSection heading={t('examShare.title')}>
      {subjects.map(({ code, name }) => (
        <PapersRow
          key={code}
          row={index.row(subjectRow(code))}
          toggle={index.toggleRow}
          title={name}
          code={code}
        />
      ))}
      {searching && <Skeleton count={2} />}
      {!searching && !subjects.length && (
        <Text size="sm" c="muted" px="space6" py="space4">
          {t('examShare.noSubjects')}
        </Text>
      )}
    </ListSection>
  )
}
