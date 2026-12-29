import { BookOpen } from 'lucide-react'
import { EmptyState, Tooltip, UnstyledButton } from '@mantine/core'
import { Skeleton } from '@app/components/ui'
import { DueChip } from '@app/features/assignments/DueChip'
import { CourseRow } from '@app/features/courses/CourseRow'
import { dayShort } from '@app/features/timetable/timetable'
import type { LectureMeeting } from '@app/generated/persistence'
import { t } from '@app/i18n'
import { addCivilDays, civilWeekday } from '@app/lib/civil-date'
import { tokyoToday } from '@app/lib/clock'
import { useSharedRecords } from '@app/stores/shared-records'
import type { LectureListState } from './use-lecture-list'
import styles from './lectures.module.scss'

const dayLabel = (date: string, today: string) => {
  if (date === today) return t('common.today')
  if (date === addCivilDays(today, 1)) return t('common.tomorrow')
  return t(dayShort[civilWeekday(date) - 1])
}

const meetingLabel = (meeting: LectureMeeting, today: string) =>
  meeting.inClass
    ? t('common.now')
    : `${dayLabel(meeting.date, today)} ${meeting.startTime.replace(/^0/, '')}`

interface LectureRowsProps {
  list: LectureListState
  /** The lecture open beside the list. */
  selected?: string
  choose: (courseId: string, assignmentId?: string) => void
}

/** The quarter's lectures, each with its next class and its nearest work. */
export function LectureRows({ list, selected, choose }: LectureRowsProps) {
  const { assignments } = useSharedRecords()
  if (list.loading) return <Skeleton count={5} />
  if (!list.lectures.length)
    return (
      <EmptyState
        size="sm"
        icon={<BookOpen />}
        description={t(
          list.hasLectures
            ? 'lectures.noMatchingLectures'
            : 'lectures.noLecturesOnThisQuarters'
        )}
      />
    )
  const today = tokyoToday(list.now)
  const rows = list.lectures.map((lecture) => {
    const meeting = list.nextByCourse?.[lecture.id]
    const workId = list.taskView?.nearestByCourse[lecture.id]
    const due = workId && list.taskView?.deadlines[workId]
    return {
      lecture,
      inClass: meeting?.inClass,
      meta: [lecture.code, meeting && meetingLabel(meeting, today), meeting?.room]
        .filter(Boolean)
        .join(' · '),
      work: workId && due ? { id: workId, due } : undefined,
      workTitle: assignments.find((item) => item.id === workId)?.title,
    }
  })
  return rows.map(({ lecture, inClass, meta, work, workTitle }) => (
    <CourseRow
      key={lecture.id}
      kind="lecture"
      title={lecture.title}
      meta={meta}
      color={lecture.color}
      now={inClass}
      selected={selected === lecture.id}
      trailing={
        work && (
          <Tooltip label={workTitle ?? t('common.assignments')}>
            <UnstyledButton
              className={styles.lectureRowDue}
              data-course-due
              onClick={() => choose(lecture.id, work.id)}
            >
              <DueChip due={work.due} />
            </UnstyledButton>
          </Tooltip>
        )
      }
      onOpen={() => choose(lecture.id)}
    />
  ))
}
