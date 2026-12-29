import { Button, DataList, Text } from '@mantine/core'
import { Plus } from 'lucide-react'
import type { FinderRowView } from '@app/api/finder-query'
import { Syllabus } from '@app/features/courses/Syllabus'
import { t } from '@app/i18n'
import { creditText } from '@app/lib/academic'
import { clashText, type FinderCourse } from '@app/lib/course-query'
import { courseActions } from '@app/stores/course-actions'
import { attempt } from '@app/stores/notifications'
import { Fact, MeetingTimes, PlanningPanel, type MeetingTime } from './PlanningPanel'
import { usePlanner } from './use-planner'

const meetingTime = (entry: FinderCourse['schedule'][number]): MeetingTime => {
  const room = entry.room ?? ''
  if (entry.kind !== 'weekly' || !entry.day || !entry.periods)
    return { time: t('timetable.intensiveUnscheduled'), room }
  return { day: entry.day, time: `${entry.periods[0]}-${entry.periods[1]}`, room }
}

interface OfferingPanelProps {
  row: FinderRowView
}

/** A syllabus search result, with Add at the bottom. */
export function OfferingPanel({ row }: OfferingPanelProps) {
  const { finder } = usePlanner()
  const { course, clashes } = row
  const placed = finder.placedOfferingIds.has(course.id)
  const add = () => attempt(courseActions.addFromCatalog([course.id]))
  return (
    <PlanningPanel
      title={course.title}
      subtitle={`${course.code} · ${course.quarters.join(' ')}`}
      instructor={course.instructors.join(' / ')}
      foot={
        <>
          {!placed && clashes.length > 0 && (
            <Text size="sm" c="warn" me="auto">
              {clashText(clashes)}
            </Text>
          )}
          <Button
            disabled={placed}
            leftSection={!placed && <Plus size={14} aria-hidden />}
            onClick={add}
          >
            {placed ? t('courses.onTimetable') : t('common.add')}
          </Button>
        </>
      }
    >
      <DataList labelWidth="5em">
        <Fact label={t('common.schedule')}>
          {course.schedule.length ? (
            <MeetingTimes meetings={course.schedule.map(meetingTime)} />
          ) : (
            '—'
          )}
        </Fact>
        <Fact label={t('courses.credits')}>{creditText(course.credits, t)}</Fact>
      </DataList>
      <Syllabus key={course.syllabusUrl} url={course.syllabusUrl} />
    </PlanningPanel>
  )
}
