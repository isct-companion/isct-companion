import {
  Button,
  Group,
  NumberInput,
  SimpleGrid,
  Stack,
  Text,
  TextInput,
} from '@mantine/core'
import { isNotEmpty, useForm } from '@mantine/form'
import { useState } from 'react'
import { FormActions, Modal } from '@app/components/ui'
import type { IntensiveSchedule } from '@app/lib/model'
import { scheduleQuery } from '@app/api/core-query'
import {
  focusField,
  focusFirstError,
  useFormGuard,
} from '@app/hooks/use-submission-guard'
import { t } from '@app/i18n'
import { periodsLabel } from '@app/lib/periods'
import { courseActions } from '@app/stores/course-actions'
import { courseEditors } from '@app/stores/course-editors'
import { notify } from '@app/stores/notifications'

interface IntensiveEditorProps {
  courseId: string
  /** Absent until dates are first set. */
  schedule?: IntensiveSchedule
}

/** The days of a course without a weekly slot. */
export function IntensiveEditor({ courseId, schedule }: IntensiveEditorProps) {
  // The schedule as the editor opened on it, which Core checks the save against.
  const [edited] = useState(schedule)
  const form = useForm({
    initialValues: {
      from: schedule?.from ?? '',
      to: schedule?.to ?? '',
      first: schedule?.periods[0] ?? 1,
      last: schedule?.periods[1] ?? 6,
      days: schedule?.days ?? [],
    },
    // Core reads no date from an empty field.
    validate: {
      from: isNotEmpty(t('forms.required')),
      to: isNotEmpty(t('forms.required')),
    },
  })
  const run = useFormGuard(form)
  const { from, to, first, last, days } = form.values

  const close = () => courseEditors.editIntensive(null)
  const save = async ({ from, to, first, last, days }: typeof form.values) => {
    const draft = { from, to, days, periods: [first, last] as [number, number] }
    await courseActions.saveIntensiveDates(courseId, draft, edited)
    close()
    notify.info(t('app.intensiveDatesSaved'))
  }
  const quickSet = async (button: HTMLButtonElement) => {
    const missing = (['from', 'to'] as const).filter(
      (field) => form.validateField(field).hasError
    )
    if (missing.length) {
      focusField(button.form ?? undefined, missing[0])
      return
    }
    try {
      const everyDay = await scheduleQuery({
        kind: 'intensiveDays',
        from,
        to,
        periods: [first, last],
      })
      form.setFieldValue('days', everyDay)
      form.clearErrors()
    } catch (cause) {
      form.setFieldError(
        'root',
        cause instanceof Error ? cause.message : t('courses.invalidRange')
      )
    }
  }
  return (
    <Modal
      opened
      busy={form.submitting}
      onClose={close}
      title={t('courses.intensiveDates')}
      size="lg"
    >
      <form
        noValidate
        aria-busy={form.submitting}
        onSubmit={form.onSubmit((values) => run(() => save(values)), focusFirstError)}
      >
        <Stack>
          <SimpleGrid cols={2} spacing="space6">
            <TextInput
              type="date"
              required
              label={t('courses.from')}
              {...form.getInputProps('from')}
            />
            <TextInput
              type="date"
              required
              label={t('courses.to')}
              {...form.getInputProps('to')}
            />
          </SimpleGrid>
          <SimpleGrid cols={2} spacing="space6">
            <NumberInput
              label={t('courses.firstPeriod')}
              min={1}
              max={10}
              {...form.getInputProps('first')}
              onChange={(v) => form.setFieldValue('first', Number(v))}
            />
            <NumberInput
              label={t('courses.lastPeriod')}
              min={1}
              max={10}
              {...form.getInputProps('last')}
              onChange={(v) => form.setFieldValue('last', Number(v))}
            />
          </SimpleGrid>
          <Button variant="light" onClick={(event) => void quickSet(event.currentTarget)}>
            {t('courses.setEveryDayInRange')}
          </Button>
          {days.map((day, index) => (
            <Group key={day.date} justify="space-between">
              <Text>
                {[day.date, periodsLabel(day.periods)].filter(Boolean).join(' · ')}
              </Text>
              <Button
                variant="subtle"
                color="danger"
                onClick={() => form.removeListItem('days', index)}
              >
                {t('common.remove')}
              </Button>
            </Group>
          ))}
          <FormActions
            error={form.errors.root}
            busy={form.submitting}
            onCancel={close}
            submitProps={{ disabled: !days.length }}
          />
        </Stack>
      </form>
    </Modal>
  )
}
