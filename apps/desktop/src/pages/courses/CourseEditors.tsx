import type { WorkspaceOverview } from '@app/api/core-query'
import { useCourseEditors } from '@app/stores/course-editors'
import { useSharedRecords } from '@app/stores/shared-records'
import { CourseEditor } from './CourseEditor'
import { EventEditor, NewEventEditor, TermDialog } from './editors'
import { IntensiveEditor } from './IntensiveEditor'

interface CourseEditorsProps {
  overview: WorkspaceOverview
}

/** The course, event, intensive-dates and new-term editors. The shell mounts
 * this once; pages open an editor through `courseEditors`. */
export function CourseEditors({ overview }: CourseEditorsProps) {
  const { course: courseForm, event: eventForm, ...open } = useCourseEditors()
  const { courses, intensiveSchedules } = useSharedRecords()
  const intensiveCourse =
    open.intensiveCourseId && courses.find(({ id }) => id === open.intensiveCourseId)
  return (
    <>
      {intensiveCourse && (
        <IntensiveEditor
          courseId={intensiveCourse.id}
          schedule={intensiveSchedules.find(
            ({ courseId }) => courseId === intensiveCourse.id
          )}
        />
      )}
      {courseForm && (
        <CourseEditor
          key={courseForm.course?.id ?? 'new'}
          {...courseForm}
          placement={courseForm.course && overview.placements[courseForm.course.id]}
          quarterShown={overview.term === courseForm.term}
        />
      )}
      {eventForm?.event && (
        <EventEditor
          key={eventForm.event.id}
          event={eventForm.event}
          term={eventForm.term}
        />
      )}
      {eventForm && !eventForm.event && (
        <NewEventEditor
          key={`new:${eventForm.slot?.day}:${eventForm.slot?.periods}`}
          term={eventForm.term}
          slot={eventForm.slot}
        />
      )}
      {open.addingTerm && (
        <TermDialog
          existing={overview.allTerms}
          defaultYear={Number(overview.currentTerm.slice(0, 4))}
        />
      )}
    </>
  )
}
