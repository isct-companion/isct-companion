import {
  Alert,
  Button,
  Group,
  Select,
  SimpleGrid,
  Stack,
  Text,
  TextInput,
} from '@mantine/core'
import type { FormEvent } from 'react'
import { FormActions } from '@app/components/ui'
import type { ExamSchedule, ExamView } from '@app/generated/persistence'
import { focusFirstError } from '@app/hooks/use-submission-guard'
import { t } from '@app/i18n'
import { shownDate } from '@app/lib/civil-date'
import { useExamEditor, type ExamEditorProps } from './use-exam-editor'

const timeRange = ({ startTime, endTime }: ExamSchedule) =>
  startTime && endTime ? `${startTime}–${endTime}` : t('exam.timeNotAnnounced')
const scheduleText = (schedule: ExamSchedule) =>
  [schedule.date, timeRange(schedule), schedule.room].filter(Boolean).join(' · ')
const publishedHint = (changed: boolean, value: string) =>
  changed ? t('exam.sourceValue', { value: value || '—' }) : undefined

/** All exam surfaces use the same editor. One Save applies the course link
 * and the schedule form together; the form saves only what differs from the
 * published exam, so later source corrections still reach every field the
 * user left alone. */
export function ExamEditor(props: ExamEditorProps) {
  const { exam } = props
  const { source } = exam
  const editor = useExamEditor(props)
  const { form, published, error } = editor
  const saving = form.submitting
  const timesChanged =
    exam.startTime !== source.startTime || exam.endTime !== source.endTime

  const fieldChanged = (event: FormEvent<HTMLFormElement>) => {
    editor.touched()
    const field: EventTarget = event.target
    if (field instanceof HTMLInputElement) form.clearFieldError(field.name)
  }

  return (
    <Stack>
      {exam.conflict && (
        <ConflictNotice exam={exam} disabled={saving} settle={editor.settle} />
      )}
      {published ? (
        <CourseLink exam={exam} editor={editor} />
      ) : (
        <Text size="sm" c="muted">
          {t('exam.markedOnTheCalendar')}
        </Text>
      )}
      <form
        ref={editor.element}
        noValidate
        onChange={fieldChanged}
        onSubmit={form.onSubmit(editor.save, focusFirstError)}
      >
        <Stack>
          <Text size="sm" c="muted">
            {t('exam.fieldsYouChangeStayYours')}
          </Text>
          {exam.notes && (
            <Text size="sm" c="muted">
              {exam.notes}
            </Text>
          )}
          <TextInput
            name="date"
            type="date"
            label={t('common.date')}
            required
            {...form.getInputProps('date')}
            description={publishedHint(exam.date !== source.date, source.date)}
          />
          <Stack gap="space2">
            <SimpleGrid cols={2} spacing="space6">
              <TextInput
                name="startTime"
                type="time"
                label={t('common.startTime')}
                {...form.getInputProps('startTime')}
              />
              <TextInput
                name="endTime"
                type="time"
                label={t('common.endTime')}
                {...form.getInputProps('endTime')}
              />
            </SimpleGrid>
            {timesChanged && (
              <Text size="sm" c="muted">
                {publishedHint(true, timeRange(source))}
              </Text>
            )}
          </Stack>
          <TextInput
            name="room"
            label={t('common.room')}
            {...form.getInputProps('room')}
            description={
              publishedHint(exam.room !== source.room, source.room) ?? exam.roomPlace
            }
          />
          <FormActions
            submitProps={{ loading: saving }}
            start={
              <>
                {(!published || exam.courseId) && (
                  <Button
                    variant="subtle"
                    color="danger"
                    disabled={saving}
                    onClick={editor.remove}
                  >
                    {t('common.delete')}
                  </Button>
                )}
                {exam.edited && (
                  <Button variant="subtle" disabled={saving} onClick={editor.reset}>
                    {t('exam.resetToSource')}
                  </Button>
                )}
              </>
            }
          />
          {/* Under the buttons, so a retried Save stays where it was. */}
          {error && (
            <Text size="sm" c="danger" role="alert">
              {error}
            </Text>
          )}
          {editor.saved && (
            <Text size="sm" c="muted" role="status">
              {t('exam.examSaved')}
            </Text>
          )}
        </Stack>
      </form>
    </Stack>
  )
}

interface ConflictNoticeProps {
  exam: ExamView
  disabled: boolean
  settle: (schedule: ExamSchedule) => void
}

/** The published timetable moved past the person's edit: what each says, and
 * which to take. */
function ConflictNotice({ exam, disabled, settle }: ConflictNoticeProps) {
  const { conflict, source } = exam
  if (!conflict) return null
  const yours = (
    <Text size="sm">{t('exam.yourEditValue', { value: scheduleText(exam) })}</Text>
  )
  if (conflict.removed)
    return (
      <Alert color="warn" role="status" title={t('exam.noLongerInThePublished')}>
        {yours}
      </Alert>
    )
  return (
    <Alert color="warn" role="status" title={t('exam.thePublishedTimetableChangedAfter')}>
      {yours}
      <Text size="sm">
        {t('exam.publishedNowValue', { value: scheduleText(source) })}
      </Text>
      <Text size="sm">
        {t('exam.whenYouEditedValue', { value: scheduleText(conflict.base) })}
      </Text>
      <Group gap="space4" mt="space3">
        <Button variant="light" disabled={disabled} onClick={() => settle(source)}>
          {t('exam.usePublished')}
        </Button>
        <Button variant="subtle" disabled={disabled} onClick={() => settle(exam)}>
          {t('exam.keepMine')}
        </Button>
      </Group>
    </Alert>
  )
}

interface CourseLinkProps {
  exam: ExamView
  editor: ReturnType<typeof useExamEditor>
}

/** The course a published exam belongs to. */
function CourseLink({ exam, editor }: CourseLinkProps) {
  const { form, courseId, courses, others } = editor
  const options = (courses ?? []).map(({ id, title, code }) => ({
    value: id,
    label: `${title} · ${code}`,
  }))
  const otherExams = others.map(
    ({ title, code, date }) => `${title || code} · ${shownDate(date)}`
  )
  const choose = (value: string | null) => {
    editor.touched()
    form.setFieldValue('courseId', value ?? undefined)
  }
  return (
    <Stack gap="space2">
      <Select
        label={t('exam.linkedCourse')}
        value={courseId}
        onChange={choose}
        description={exam.autoLinked ? t('exam.matchedByCourseCode') : undefined}
        data={[{ value: '', label: t('common.notLinked') }, ...options]}
        searchable
        disabled={form.submitting || !courses}
      />
      {otherExams.length > 0 && (
        <Text size="sm" c="muted">
          {t('exam.thisCourseAlsoHasExams', { exams: otherExams.join(', ') })}
        </Text>
      )}
    </Stack>
  )
}
