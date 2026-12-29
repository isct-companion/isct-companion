import { EmptyState, Text, Title } from '@mantine/core'
import { ExamCards } from '@app/features/exams/ExamCards'
import { t } from '@app/i18n'
import type { Assignment } from '@app/lib/model'
import { useCoursePage } from './course-page'
import { LmsAssignmentCard } from './LmsAssignmentCard'
import { LmsSection } from './LmsSection'
import type { CourseNotes } from './use-course-notes'
import { toggled } from './use-lms-reader'
import type { OutlineState } from './use-outline-reading'

interface OutlineTitleProps {
  children: string
}

/** Names a part of the outline that is no section of the course. */
function OutlineTitle({ children }: OutlineTitleProps) {
  return (
    <Title order={2} size="h4" c="muted" mt="space6" mb="space3" px="space4">
      {children}
    </Title>
  )
}

interface OutlineContentProps {
  state: OutlineState
  /** The lessons are shown as pages (`useOutlineReading`). */
  paged: boolean
  notes: CourseNotes
}

/** The whole course in the order Core lays it out, or what a search leaves. */
export function OutlineContent({ state, paged, notes }: OutlineContentProps) {
  const { view } = useCoursePage()
  const { courseDetail, content, hits, sections, searching, shownAssignments } = view
  const { folded, setFolded, openDetails, setOpenDetails, query } = state
  // Exams first; the timetable's exam-week classes follow as their own group.
  const exams = [...(courseDetail?.exams ?? []), ...(courseDetail?.examClasses ?? [])]
  const rows = sections
    .filter((section) => !hits || hits.sections.has(section.section))
    .map((section) => {
      const id = `section:${section.id}`
      return {
        id,
        section,
        isOpen: paged || !folded.includes(id) || Boolean(query),
        assignments: shownAssignments(section.assignmentIds),
      }
    })
  const otherAssignments = shownAssignments(content?.otherAssignmentIds ?? [])
  const nothingFound = hits && !hits.sections.size && !hits.assignments.size

  const card = (assignment: Assignment) => (
    <LmsAssignmentCard
      key={assignment.id}
      assignment={assignment}
      showBody={Boolean(searching) || openDetails.includes(assignment.id)}
      toggleBody={
        searching
          ? undefined
          : () => setOpenDetails((list) => toggled(list, assignment.id))
      }
    />
  )
  return (
    <>
      {notes.error && (
        <Text size="sm" c="danger" role="alert">
          {notes.error}
        </Text>
      )}
      {exams.length > 0 && (
        <section aria-label={t('common.exams')}>
          <OutlineTitle>{t('common.exams')}</OutlineTitle>
          <ExamCards exams={exams} />
        </section>
      )}
      {!paged && <OutlineTitle>{t('syncStatus.dataset.courseContent')}</OutlineTitle>}
      {rows.map(({ id, section, isOpen, assignments }) => (
        <LmsSection
          key={id}
          section={section}
          isOpen={isOpen}
          toggle={() => setFolded((list) => toggled(list, id))}
          paged={paged}
          reading={state.readingSection === id}
          notes={notes}
        >
          {assignments.map(card)}
        </LmsSection>
      ))}
      {!sections.length && (
        <EmptyState size="sm" description={t('lms.noCourseContentSyncedYet')} />
      )}
      {sections.length > 0 && nothingFound && (
        <EmptyState
          size="sm"
          role="status"
          description={t('lms.nothingInThisCourseMatches', { query: searching })}
        />
      )}
      <div data-page={paged ? 'activities' : undefined}>
        {otherAssignments.length > 0 && (
          <section data-reading-section="assignments">
            <OutlineTitle>{t('common.assignments')}</OutlineTitle>
            {otherAssignments.map(card)}
          </section>
        )}
      </div>
    </>
  )
}
