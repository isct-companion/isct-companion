import { BookOpen, Eye, EyeOff, Files, Globe, Pencil, Trash2 } from 'lucide-react'
import { Button, DataList, Group, Stack, Text } from '@mantine/core'
import { useScheduleQuery, type CourseDetail } from '@app/api/core-query'
import { confirmAction } from '@app/components/confirm'
import { Notice } from '@app/components/ui'
import { PlaceButton } from '@app/features/courses/PlaceButton'
import { Syllabus } from '@app/features/courses/Syllabus'
import { examWhen } from '@app/features/exams/ExamCards'
import { useOpenPage } from '@app/features/navigation'
import { dayShort } from '@app/features/timetable/timetable'
import type { CourseConflict } from '@app/generated/persistence'
import { useClock } from '@app/hooks/use-clock'
import { t } from '@app/i18n'
import { creditText } from '@app/lib/academic'
import { tokyoToday } from '@app/lib/clock'
import type { Course } from '@app/lib/model'
import { periodsLabel } from '@app/lib/periods'
import { courseEditors } from '@app/stores/course-editors'
import { attempt } from '@app/stores/notifications'
import { workspaceActions } from '@app/stores/workspace'
import { ClassGroupSwitch } from './ClassGroupPicker'
import { Fact, MeetingTimes, PlanningPanel } from './PlanningPanel'
import { usePlanner } from './use-planner'

const ICON = { size: 14, 'aria-hidden': true } as const

interface CoursePanelProps {
  course: Course
}

/**
 * A timetable course. Removing lives only here, at the bottom, so it always
 * takes two clicks.
 */
export function CoursePanel({ course }: CoursePanelProps) {
  const { planning } = usePlanner()
  const now = useClock()
  const detail = useScheduleQuery({
    kind: 'courseDetail',
    courseId: course.id,
    now,
  }).value
  const groups = useScheduleQuery({ kind: 'classGroups', today: tokyoToday(now) }).value
  const groupChoices = (groups ?? []).filter((choice) =>
    choice.courses.some((item) => item.id === course.id)
  )
  const exams = detail?.exams ?? []
  const conflicts = (planning?.conflicts ?? []).filter(
    (conflict) => conflict.courseId === course.id
  )
  return (
    <PlanningPanel
      title={course.title}
      subtitle={`${course.code} · ${course.termId.replace('-', ' ')}`}
      instructor={course.instructor}
      color={course.color}
      places={<Places course={course} lmsUrl={detail?.lmsUrl} />}
      notice={
        conflicts.length > 0 && <ConflictNotice course={course} conflicts={conflicts} />
      }
      foot={<CourseActions course={course} />}
    >
      {/* As wide as the longest label shown, one em a kanji. */}
      <DataList labelWidth={groupChoices.length ? '10em' : '5em'}>
        <Fact label={t('common.schedule')}>{detail && <Schedule detail={detail} />}</Fact>
        {groupChoices.length > 0 && (
          <Fact label={t('courses.physicsGroup')}>
            {groupChoices.map((choice) => (
              <ClassGroupSwitch
                key={choice.semester}
                choice={choice}
                onChange={(group) =>
                  attempt(workspaceActions.setClassGroup(choice.semester, group))
                }
              />
            ))}
          </Fact>
        )}
        <Fact label={t('courses.credits')}>
          {creditText(course.creditSplit, t, course.credits)}
        </Fact>
        {exams.length > 0 && (
          // One line each: enough to see a clash while planning; the cards
          // and their editor are in Lectures.
          <Fact label={t('common.exams')}>
            {exams.map((exam) => (
              <div key={exam.key}>{examWhen(exam)}</div>
            ))}
          </Fact>
        )}
      </DataList>
      {detail && <Syllabus key={detail.syllabusUrl} url={detail.syllabusUrl} />}
    </PlanningPanel>
  )
}

interface PlacesProps {
  course: Course
  lmsUrl?: string | null
}

/** Where else the course opens. */
function Places({ course, lmsUrl }: PlacesProps) {
  const { openLecture, openPastExams, openWeb } = useOpenPage()
  return (
    <>
      <PlaceButton
        icon={BookOpen}
        label={t('common.lectures')}
        title={t('courses.openInLectures')}
        leaves
        open={() => openLecture(course.id, { term: course.termId })}
      />
      <PlaceButton
        icon={Files}
        label={t('examShare.title')}
        title={t('courses.openInPastExams')}
        leaves
        open={() => openPastExams(course.id)}
      />
      {lmsUrl && (
        <PlaceButton
          icon={Globe}
          label="LMS"
          title={t('courses.openLms')}
          leaves
          open={() => openWeb(lmsUrl, 'timetable')}
        />
      )}
    </>
  )
}

interface ConflictNoticeProps {
  course: Course
  /** This course's clashes on the quarter template, from Core. */
  conflicts: CourseConflict[]
}

/** What the course clashes with, and the ways out of it. */
function ConflictNotice({ course, conflicts }: ConflictNoticeProps) {
  const {
    finder,
    panel,
    startSearch,
    openCourse,
    closePanel,
    canRemovePlan,
    removePlan,
  } = usePlanner()
  const findOtherTimes = () => {
    // Class groups share the code without the "-NN" class suffix.
    const key = course.code.replace(/-\d+$/, '') || course.title
    closePanel()
    finder.replace([key])
    startSearch()
  }
  return (
    <Notice
      tone="danger"
      role="region"
      mx="space7"
      mt="space5"
      data-course-conflict
      aria-label={t('courses.timeConflict')}
      action={
        <Button size="compact-xs" variant="light" onClick={findOtherTimes}>
          {t('courses.findAnotherClassTime')}
        </Button>
      }
    >
      <Text inherit fw={600}>
        {t('courses.timeConflict')}
      </Text>
      <Stack component="ul" gap="space2">
        {conflicts.map(({ day, startTime, endTime, withCourseId, withTitle }) => (
          <Group
            component="li"
            gap="space3"
            c="ink"
            key={`${day}-${startTime}-${withCourseId ?? withTitle}`}
          >
            <Text inherit>
              {t(dayShort[day - 1])} {startTime}–{endTime}
            </Text>
            <Text inherit>{withTitle}</Text>
            {withCourseId && (
              <Button
                size="compact-xs"
                variant="subtle"
                onClick={() => openCourse(withCourseId, panel?.over ?? 'list')}
              >
                {t('courses.open')}
              </Button>
            )}
            {withCourseId && canRemovePlan(withCourseId) && (
              <Button
                size="compact-xs"
                variant="subtle"
                color="danger"
                onClick={() => void removePlan(withCourseId)}
              >
                {t('common.remove')}
              </Button>
            )}
          </Group>
        ))}
      </Stack>
    </Notice>
  )
}

interface CourseActionsProps {
  course: Course
}

/** What is changed about the course, along the panel's foot. */
function CourseActions({ course }: CourseActionsProps) {
  const { term, overview, canRemovePlan, removePlan, setOnTimetable } = usePlanner()
  const timetable = overview.placements[course.id]?.timetable

  // A course the person made is taken off the timetable, any other out of
  // the plan.
  const removal = () => {
    if (timetable?.kind === 'manual' && timetable.visible)
      return () => setOnTimetable(course.id, false)
    return canRemovePlan(course.id) ? () => removePlan(course.id) : undefined
  }
  const remove = removal()

  const toggleLmsCourse = async (visible: boolean) => {
    const confirmed =
      visible ||
      (await confirmAction(
        t('courses.hideLmsTimetableTitle', { title: course.title }),
        t('courses.hideLmsTimetable')
      ))
    if (confirmed) await setOnTimetable(course.id, visible)
  }

  return (
    <>
      <Button
        variant="subtle"
        leftSection={<Pencil {...ICON} />}
        onClick={() => courseEditors.editCourse({ course, term })}
      >
        {t('common.edit')}
      </Button>
      {remove && (
        <Button
          color="danger"
          variant="subtle"
          leftSection={<Trash2 {...ICON} />}
          onClick={() => void remove()}
        >
          {t('common.remove')}
        </Button>
      )}
      {timetable?.kind === 'lms' && (
        <Button
          variant="subtle"
          leftSection={timetable.visible ? <EyeOff {...ICON} /> : <Eye {...ICON} />}
          onClick={() => void toggleLmsCourse(!timetable.visible)}
        >
          {t(timetable.visible ? 'courses.hideLmsTimetable' : 'courses.showLmsTimetable')}
        </Button>
      )}
    </>
  )
}

/** A meeting's clock, or its periods where the teaching periods end before
 * them. */
const meetingClock = ({
  periods,
  startTime,
  endTime,
}: CourseDetail['meetings'][number]) => {
  if (startTime || !periods?.length) return `${startTime}–${endTime}`
  return periodsLabel([Math.min(...periods), Math.max(...periods)]) ?? ''
}

interface ScheduleProps {
  detail: CourseDetail
}

/** When and where the course meets, then what is known of its rooms. */
function Schedule({ detail }: ScheduleProps) {
  const { meetings, rooms, roomConflicts } = detail
  // A meeting's room, with where it is when that is known.
  const roomLine = (label: string) =>
    rooms.find((room) => room.label === label)?.line ?? label
  const times = meetings.flatMap((meeting) =>
    meeting.days.map((day) => ({
      day,
      time: meetingClock(meeting),
      room: roomLine(meeting.roomLabel),
    }))
  )
  const otherRooms = rooms.filter(
    (room) => room.line && !meetings.some((meeting) => meeting.roomLabel === room.label)
  )
  return (
    <>
      {meetings.length ? (
        <MeetingTimes meetings={times} />
      ) : (
        t('timetable.intensiveUnscheduled')
      )}
      {otherRooms.map((room) => (
        <Text size="sm" c="muted" key={room.label}>
          {room.line}
        </Text>
      ))}
      {roomConflicts.map((conflict) => (
        <Text size="sm" c="warn" key={`${conflict.room}:${conflict.schoolRoom}`}>
          {t('courses.roomChangedBySchool', {
            room: conflict.room,
            school: conflict.schoolRoom,
          })}
        </Text>
      ))}
    </>
  )
}
