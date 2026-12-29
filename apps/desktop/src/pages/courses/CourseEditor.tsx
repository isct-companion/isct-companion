import {
  Checkbox,
  ColorInput,
  NumberInput,
  Select,
  SimpleGrid,
  TextInput,
} from '@mantine/core'
import { useForm } from '@mantine/form'
import { useState } from 'react'
import { scheduleQuery } from '@app/api/core-query'
import {
  COURSE_PALETTE,
  type CoursePlacementActions,
  type MeetingProblem,
} from '@app/generated/persistence'
import {
  focusField,
  focusFirstError,
  useFormGuard,
} from '@app/hooks/use-submission-guard'
import { t, type MessageKey } from '@app/i18n'
import type {
  Course,
  InstructionLanguage,
  IntensiveSchedule,
  Meeting,
  TermId,
} from '@app/lib/model'
import { classSlots, resolvedTeachingPeriods } from '@app/lib/timetable-layout'
import { courseActions } from '@app/stores/course-actions'
import { courseEditors } from '@app/stores/course-editors'
import { notify } from '@app/stores/notifications'
import { useSharedRecords } from '@app/stores/shared-records'
import { EditorDrawer } from './EditorDrawer'
import {
  blankRow,
  intensiveValues,
  meetingFromRow,
  rowFromMeeting,
  type CourseValues,
  type IntensiveValues,
  type MeetingRow,
} from './course-form'
import { IntensiveFields } from './IntensiveFields'
import { MeetingFields } from './MeetingFields'

const LANGUAGES: { value: InstructionLanguage; label: MessageKey }[] = [
  { value: 'ja', label: 'courses.japanese' },
  { value: 'en', label: 'courses.english' },
  { value: 'ja-en', label: 'courses.japaneseEnglish' },
  { value: 'other', label: 'courses.other' },
]

/** What the form says for each problem Core finds with a meeting, and the
 * field of the meeting's row that puts it right. */
const MEETING_PROBLEMS: Record<
  MeetingProblem,
  { message: MessageKey; field: keyof MeetingRow }
> = {
  times: { message: 'courses.aMeetingMustEndAfter', field: 'endTime' },
  periods: { message: 'courses.aMeetingsPeriodsMustRun', field: 'slot' },
}

/** Whether any of the dates were filled in: they are optional, but not half set. */
const hasDates = ({ from, to, days }: IntensiveValues) =>
  Boolean(from || to || days.length)

interface CourseEditorProps {
  /** Absent for a new course. */
  course?: Course
  /** The course's dates, once any are set. */
  schedule?: IntensiveSchedule
  term: TermId
  placement?: CoursePlacementActions
  /** Whether `placement` is of the quarter edited. */
  quarterShown: boolean
}

export function CourseEditor({
  course,
  schedule,
  term,
  placement,
  quarterShown,
}: CourseEditorProps) {
  const { academicProfile } = useSharedRecords()
  const slots = classSlots(resolvedTeachingPeriods(academicProfile.teachingPeriods))
  // The school's fields of a course the person did not make are read-only.
  const owned = !course || Boolean(placement?.owned)
  // A course without a weekly slot meets on dates instead.
  const dated = Boolean(course && !course.meetings.length)
  // The dates as the editor opened on them, which Core checks the save against.
  const [editedDates] = useState(schedule)
  const removable = quarterShown && Boolean(placement?.canRemovePlan)
  const timetable = course ? placement?.timetable : { kind: 'manual', visible: true }

  const form = useForm<CourseValues>({
    initialValues: {
      title: course?.title ?? '',
      code: course?.code ?? '',
      instructor: course?.instructor ?? '',
      credits: course?.credits ?? 2,
      language: course?.instructionLanguage ?? 'ja',
      color: course?.color ?? COURSE_PALETTE[0],
      url: course?.url ?? '',
      onTimetable: undefined,
      meetings: course?.meetings.length
        ? course.meetings.map((meeting) => rowFromMeeting(meeting, slots))
        : [blankRow(slots)],
      intensive: intensiveValues(schedule),
    },
    // Not `isNotEmpty`, which also refuses the blanks Core takes.
    validate: {
      title: (title) => !title && t('forms.required'),
      code: (code) => owned && !code && t('forms.required'),
      intensive: {
        from: (from, { intensive }) =>
          hasDates(intensive) && !from && t('forms.required'),
        to: (to, { intensive }) => hasDates(intensive) && !to && t('forms.required'),
        days: (days, { intensive }) =>
          hasDates(intensive) && !days.length && t('courses.setClassDates'),
      },
    },
  })
  const run = useFormGuard(form)
  const onTimetable = form.values.onTimetable ?? timetable?.visible

  const close = () => courseEditors.editCourse(null)
  const saveDates = async (course: Course, values: CourseValues) => {
    const { from, to, first, last, days } = values.intensive
    await courseActions.saveIntensiveDates(
      course.id,
      { from, to, days, periods: [first, last] },
      editedDates
    )
    // They are stored: a retry of the rest does not send them again.
    form.resetDirty(values)
  }
  const save = async (values: CourseValues, meetings: Meeting[]) => {
    if (course && form.isDirty('intensive') && hasDates(values.intensive))
      await saveDates(course, values)
    const draft = {
      title: values.title.trim(),
      instructor: values.instructor.trim(),
      color: values.color,
      onTimetable: timetable?.kind === 'lms' ? values.onTimetable : onTimetable,
    }
    const ownDraft = {
      ...draft,
      code: values.code.trim(),
      credits: values.credits,
      instructionLanguage: values.language,
      url: values.url.trim() || undefined,
      meetings,
    }
    await courseActions.save(owned ? ownDraft : draft, term, course)
    close()
    notify.info(t(course ? 'app.courseSaved' : 'app.courseAdded'))
  }
  const submit = form.onSubmit((values, event) => {
    const element = event?.currentTarget
    // A row without weekdays is an unused row of the form, not a meeting.
    const used = values.meetings.filter((row) => row.days.length)
    const meetings = used.map(meetingFromRow)
    return run(async () => {
      // Core judges the meetings as saving would (`CourseCheck`); saving
      // checks again, so a form Core has not answered for still saves.
      const check = owned ? await scheduleQuery({ kind: 'courseCheck', meetings }) : null
      if (!check?.problem) return save(values, meetings)
      const { message, field } = MEETING_PROBLEMS[check.problem]
      // Core names the meeting by its place among those sent.
      const row = `meetings.${values.meetings.indexOf(used[check.meeting ?? 0])}`
      form.setFieldError(row, t(message))
      focusField(element, `${row}.${field}`)
    })
  }, focusFirstError)

  const deletion = (course: Course) => ({
    label: t('courses.deleteCourse'),
    hint: t('courses.removeThisLocalCourseAnd'),
    question: t('courses.deleteTitleThisCannotBe', { title: course.title }),
    confirm: t('common.delete'),
    run: async () => {
      await courseActions.delete(course)
      close()
      notify.info(t('app.courseDeleted'))
    },
  })
  const planRemoval = (course: Course) => ({
    label: t('common.remove'),
    hint: t('courses.removeCoursePlanHint'),
    question: t('courses.removeCoursePlanTitle', { title: course.title }),
    confirm: t('common.remove'),
    run: async () => {
      await courseActions.removePlan(course.id, term)
      close()
      notify.info(t('courses.coursePlanRemoved'))
    },
  })
  const danger = () => {
    if (!course) return undefined
    if (owned) return deletion(course)
    return removable ? planRemoval(course) : undefined
  }

  return (
    <EditorDrawer
      title={t(course ? 'courses.editCourse' : 'courses.newCourse')}
      term={term}
      width={560}
      busy={form.submitting}
      error={form.errors.root}
      run={run}
      onClose={close}
      onSubmit={submit}
      danger={danger()}
    >
      <TextInput
        data-autofocus
        required
        label={t('courses.title')}
        {...form.getInputProps('title')}
      />
      <SimpleGrid cols={2} spacing="space6">
        <TextInput
          required
          disabled={!owned}
          label={t('courses.code')}
          {...form.getInputProps('code')}
        />
        <NumberInput
          min={0}
          step={0.5}
          disabled={!owned}
          label={t('courses.credits')}
          {...form.getInputProps('credits')}
          onChange={(credits) => form.setFieldValue('credits', Number(credits))}
        />
      </SimpleGrid>
      <TextInput label={t('courses.instructor')} {...form.getInputProps('instructor')} />
      <SimpleGrid cols={2} spacing="space6">
        <Select
          disabled={!owned}
          label={t('common.language')}
          {...form.getInputProps('language')}
          data={LANGUAGES.map(({ value, label }) => ({ value, label: t(label) }))}
        />
        <ColorInput
          label={t('courses.color')}
          aria-label={t('courses.customColor')}
          swatches={[...COURSE_PALETTE]}
          {...form.getInputProps('color')}
        />
      </SimpleGrid>
      {onTimetable !== undefined && (
        <Checkbox
          {...form.getInputProps('onTimetable', { type: 'checkbox' })}
          checked={onTimetable}
          label={t(
            timetable?.kind === 'lms'
              ? 'courses.showLmsTimetable'
              : 'courses.showOnTheTimetable'
          )}
        />
      )}
      {(owned || !dated) && <MeetingFields form={form} slots={slots} disabled={!owned} />}
      {dated && <IntensiveFields form={form} />}
    </EditorDrawer>
  )
}
