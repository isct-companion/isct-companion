import {
  Button,
  CloseButton,
  EmptyState,
  Fieldset,
  Group,
  Input,
  Paper,
  Select,
  Stack,
  TextInput,
} from '@mantine/core'
import type { UseFormReturnType } from '@mantine/form'
import { CalendarPlus } from 'lucide-react'
import { t } from '@app/i18n'
import type { ClassSlot } from '@app/lib/timetable-layout'
import { blankRow, inSlot, type CourseValues, type MeetingRow } from './course-form'
import { DayChips } from './EditorDrawer'

/** The class slots, the row's own periods when no slot has them, and a time
 * of the person's own. */
const slotOptions = (row: MeetingRow, slots: readonly ClassSlot[]) => {
  const options = slots.map((slot) => ({
    value: slot.label,
    label: `${slot.label} · ${slot.start}–${slot.end}`,
  }))
  if (row.periods.length && !slots.some((slot) => slot.label === row.slot))
    options.push({
      value: row.slot,
      label: `${row.periods[0]}-${row.periods.at(-1)} · ${row.startTime}–${row.endTime}`,
    })
  return [...options, { value: 'custom', label: t('courses.customTime') }]
}

interface MeetingFieldsProps {
  form: UseFormReturnType<CourseValues>
  slots: readonly ClassSlot[]
  disabled: boolean
}

/** When and where the course meets, a card for each meeting. */
export function MeetingFields({ form, slots, disabled }: MeetingFieldsProps) {
  const rows = form.values.meetings

  const chooseSlot = (index: number, value: string | null) => {
    if (value === null) return
    const row = rows[index]
    const slot = slots.find(({ label }) => label === value)
    const periods = value === 'custom' ? [] : row.periods
    form.clearFieldError(`meetings.${index}`)
    form.replaceListItem(
      'meetings',
      index,
      slot ? inSlot(row, slot) : { ...row, slot: value, periods }
    )
  }

  return (
    <Fieldset legend={t('courses.meetings')} disabled={disabled}>
      <Stack gap="space4">
        {rows.map((row, index) => {
          const path = `meetings.${index}`
          const error = form.errors[path]
          return (
            <Paper
              withBorder
              p="space5"
              key={index}
              onChange={() => form.clearFieldError(path)}
            >
              <Stack gap="space4">
                <DayChips
                  disabled={disabled}
                  {...form.getInputProps(`${path}.days`)}
                  value={row.days}
                />
                <Group gap="space4" wrap="nowrap">
                  <Select
                    flex={3}
                    aria-label={t('courses.period')}
                    data-path={`${path}.slot`}
                    value={row.slot}
                    onChange={(value) => chooseSlot(index, value)}
                    data={slotOptions(row, slots)}
                  />
                  <TextInput
                    flex={2}
                    aria-label={t('common.room')}
                    placeholder={t('common.room')}
                    {...form.getInputProps(`${path}.room`)}
                  />
                  <CloseButton
                    aria-label={t('courses.removeMeeting')}
                    onClick={() => form.removeListItem('meetings', index)}
                  />
                </Group>
                {row.slot === 'custom' && (
                  <Group grow gap="space4">
                    <TextInput
                      type="time"
                      aria-label={t('courses.starts')}
                      {...form.getInputProps(`${path}.startTime`)}
                    />
                    <TextInput
                      type="time"
                      aria-label={t('courses.ends')}
                      {...form.getInputProps(`${path}.endTime`)}
                    />
                  </Group>
                )}
                {error && <Input.Error role="alert">{error}</Input.Error>}
              </Stack>
            </Paper>
          )
        })}
        {!rows.length && (
          <EmptyState
            size="sm"
            icon={<CalendarPlus />}
            description={t('courses.noMeetingsAddOneAbove')}
          />
        )}
        <Button
          variant="light"
          w="fit-content"
          onClick={() => form.insertListItem('meetings', blankRow(slots))}
        >
          {t('courses.add')}
        </Button>
      </Stack>
    </Fieldset>
  )
}
