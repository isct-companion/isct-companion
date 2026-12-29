import { Button } from '@mantine/core'
import { assignmentRowStatus, submissionLabel } from '@app/lib/academic'
import { AssignmentGroupList } from '@app/features/assignments/AssignmentGroupList'
import { DueChip } from '@app/features/assignments/DueChip'
import { assignmentMenu, markAssignment } from '@app/features/assignments/marks'
import { CourseRow } from '@app/features/courses/CourseRow'
import { t } from '@app/i18n'
import type { Assignment } from '@app/lib/model'
import { useSharedRecords } from '@app/stores/shared-records'
import type { LectureListState } from './use-lecture-list'

const emptyText = ({ searching, shownTerm }: LectureListState) => {
  if (searching) return t('lectures.noMatchingAssignments')
  return t(shownTerm ? 'lectures.noAssignmentsThisQuarter' : 'lectures.noAssignments')
}

interface LectureAssignmentsProps {
  list: LectureListState
  /** The assignment open beside the list. */
  selected?: string
  choose: (courseId: string, assignmentId?: string) => void
}

/** The quarter's assignments, or every quarter's. */
export function LectureAssignments({ list, selected, choose }: LectureAssignmentsProps) {
  const { assignments, courses } = useSharedRecords()
  const { taskView, foundAssignments } = list
  const byAssignment = new Map(assignments.map((item) => [item.id, item]))
  const courseById = new Map(courses.map((course) => [course.id, course]))

  const workRow = (assignment: Assignment) => {
    const course = courseById.get(assignment.courseId)
    const due = taskView?.deadlines[assignment.id]
    const state = taskView?.states[assignment.id]
    const { finished, tone } = assignmentRowStatus(state, due)
    const finishedText = t(state === 'done' ? 'common.done' : 'common.submitted')
    return (
      <CourseRow
        key={assignment.id}
        kind="assignment"
        title={assignment.title}
        meta={`${course?.title ?? 'LMS'} · ${submissionLabel(assignment, t, state)}`}
        color={course?.color}
        tone={tone}
        selected={selected === assignment.id}
        actions={assignmentMenu(assignment, state)}
        trailing={
          due && <DueChip due={due} finished={finished ? finishedText : undefined} />
        }
        onOpen={() => choose(assignment.courseId, assignment.id)}
      />
    )
  }
  const hiddenRow = (assignment: Assignment) => {
    const course = courseById.get(assignment.courseId)
    return (
      <CourseRow
        key={assignment.id}
        kind="hidden"
        title={assignment.title}
        meta={course?.title ?? 'LMS'}
        color={course?.color}
        trailing={
          <Button
            variant="subtle"
            onClick={() => markAssignment(assignment, 'hidden', false)}
          >
            {t('common.restore')}
          </Button>
        }
      />
    )
  }
  return (
    <AssignmentGroupList
      key={list.shownTerm}
      groups={list.assignmentGroups}
      assignments={byAssignment}
      row={workRow}
      hiddenRow={hiddenRow}
      matches={
        list.searching
          ? (assignment) => Boolean(foundAssignments?.includes(assignment.id))
          : undefined
      }
      pastLabel={t('lectures.pastDeadline')}
      empty={emptyText(list)}
    />
  )
}
