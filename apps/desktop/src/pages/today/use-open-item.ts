import { useOpenPage } from '@app/features/navigation'
import { courseEditors } from '@app/stores/course-editors'
import { useSharedRecords } from '@app/stores/shared-records'

/** Opens what Today's lists and the week name only by id: an assignment on its
 * course's page, a personal event in its editor. */
export function useOpenItem() {
  const { assignments, events } = useSharedRecords()
  const { openLecture } = useOpenPage()
  const openAssignment = (assignmentId: string) => {
    const assignment = assignments.find((item) => item.id === assignmentId)
    if (assignment) openLecture(assignment.courseId, { assignmentId })
  }
  const openEvent = (eventId: string) => {
    const event = events.find((item) => item.id === eventId)
    if (event) courseEditors.editEvent({ event, term: event.termId })
  }
  return { openAssignment, openEvent }
}
