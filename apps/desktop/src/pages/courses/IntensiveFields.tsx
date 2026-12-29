import {
  Button,
  Fieldset,
  Group,
  Input,
  NumberInput,
  SimpleGrid,
  Stack,
  Text,
  TextInput,
} from '@mantine/core'
import type { UseFormReturnType } from '@mantine/form'
import { scheduleQuery } from '@app/api/core-query'
import { focusField } from '@app/hooks/use-submission-guard'
import { t } from '@app/i18n'
import { errorText } from '@app/lib/error-text'
import { periodsLabel } from '@app/lib/periods'
import type { CourseValues } from './course-form'

interface IntensiveFieldsProps {
  form: UseFormReturnType<CourseValues>
}

/** The days of a course without a weekly slot. */
export function IntensiveFields({ form }: IntensiveFieldsProps) {
  const { from, to, first, last, days } = form.values.intensive
  const error = form.errors['intensive.days']

  const setEveryDay = async (button: HTMLButtonElement) => {
    const missing = (['from', 'to'] as const).find(
      (field) => !form.values.intensive[field]
    )
    if (missing) {
      form.setFieldError(`intensive.${missing}`, t('forms.required'))
      focusField(button.form ?? undefined, `intensive.${missing}`)
      return
    }
    try {
      const everyDay = await scheduleQuery({
        kind: 'intensiveDays',
        from,
        to,
        periods: [first, last],
      })
      form.setFieldValue('intensive.days', everyDay)
      form.clearFieldError('intensive.days')
    } catch (cause) {
      form.setFieldError('intensive.days', errorText(cause))
    }
  }

  return (
    <Fieldset legend={t('courses.classDates')}>
      <Stack gap="space4">
        <SimpleGrid cols={2} spacing="space6">
          <TextInput
            type="date"
            label={t('courses.from')}
            {...form.getInputProps('intensive.from')}
          />
          <TextInput
            type="date"
            label={t('courses.to')}
            {...form.getInputProps('intensive.to')}
          />
          <NumberInput
            label={t('courses.firstPeriod')}
            min={1}
            max={10}
            {...form.getInputProps('intensive.first')}
            onChange={(period) => form.setFieldValue('intensive.first', Number(period))}
          />
          <NumberInput
            label={t('courses.lastPeriod')}
            min={1}
            max={10}
            {...form.getInputProps('intensive.last')}
            onChange={(period) => form.setFieldValue('intensive.last', Number(period))}
          />
        </SimpleGrid>
        <Button
          variant="light"
          w="fit-content"
          data-path="intensive.days"
          onClick={(event) => void setEveryDay(event.currentTarget)}
        >
          {t('courses.setEveryDayInRange')}
        </Button>
        {error && <Input.Error role="alert">{error}</Input.Error>}
        {days.map((day, index) => (
          <Group key={day.date} justify="space-between">
            <Text>
              {[day.date, periodsLabel(day.periods)].filter(Boolean).join(' · ')}
            </Text>
            <Button
              variant="subtle"
              color="danger"
              onClick={() => form.removeListItem('intensive.days', index)}
            >
              {t('common.remove')}
            </Button>
          </Group>
        ))}
      </Stack>
    </Fieldset>
  )
}
