import { isNotEmpty, useForm } from '@mantine/form'
import { Button, Fieldset, Group, Stack, Text, TextInput } from '@mantine/core'
import { notify } from '@app/stores/notifications'
import { t } from '@app/i18n'
import { FormActions } from '@app/components/ui'
import { DEFAULT_TEACHING_PERIODS, type TeachingPeriod } from '@app/generated/persistence'
import { focusFirstError, useFormGuard } from '@app/hooks/use-submission-guard'
import type { AcademicProfile } from '@app/lib/model'
import { calendarActions } from '@app/stores/calendar-actions'
import { useSharedRecords } from '@app/stores/shared-records'
import { SettingsHeader } from './parts'
import { useSettingsPage } from './settings-page'

const FIELDS = [
  { field: 'startTime', label: 'settings.classTimes.periodsStartTime' },
  { field: 'endTime', label: 'settings.classTimes.periodsEndTime' },
] as const

/** The first column, under its heading. */
const PERIODS_WIDTH = 60

/** The clock times of periods 1–12, for a program that keeps its own. */
export function ClassTimesSettings() {
  const { academicProfile: profile } = useSharedRecords()
  const { openSection } = useSettingsPage()
  /** `times` is null for the official times; `shown` is the profile the edit
   * started from, absent until something is edited. */
  const form = useForm<{
    shown?: AcademicProfile
    times: TeachingPeriod[] | null
  }>({
    initialValues: { shown: undefined, times: null },
    // Why a save failed stays on screen while the times are corrected.
    clearInputErrorOnChange: false,
    validate: {
      times: {
        startTime: isNotEmpty(t('forms.required')),
        endTime: isNotEmpty(t('forms.required')),
      },
    },
  })
  const run = useFormGuard(form)
  const { submitting: saving } = form
  const { shown } = form.values
  const custom = shown ? form.values.times : (profile.teachingPeriods ?? null)
  const times = custom ?? DEFAULT_TEACHING_PERIODS

  const edit = (next: TeachingPeriod[] | null) =>
    form.setValues({ shown: shown ?? profile, times: next })

  const setTime = (
    index: number,
    field: (typeof FIELDS)[number]['field'],
    time: string
  ) => {
    form.clearFieldError(`times.${index}.${field}`)
    edit(times.map((row, at) => (at === index ? { ...row, [field]: time } : row)))
  }

  const takeOfficial = () => {
    form.clearErrors()
    edit(null)
  }

  const save = ({ shown, times }: typeof form.values) =>
    run(async () => {
      if (!shown) return
      await calendarActions.saveProfile(shown, { ...shown, teachingPeriods: times })
      form.reset()
      notify.info(t('settings.classTimes.saved'))
    })

  return (
    <>
      <SettingsHeader
        back={{
          title: 'settings.academicCalendar.study',
          open: () => openSection('study'),
        }}
        title="settings.classTimes.title"
        description="settings.classTimes.setsTheClockTimesFor"
      />
      <form noValidate onSubmit={form.onSubmit(save, focusFirstError)}>
        <Fieldset data-setting="teaching-periods" disabled={saving}>
          <Stack gap="space3">
            <Group gap="space4" wrap="nowrap" aria-hidden>
              <Text size="sm" c="muted" w={PERIODS_WIDTH}>
                {t('settings.classTimes.periods')}
              </Text>
              <Text size="sm" c="muted" flex={1}>
                {t('common.startTime')}
              </Text>
              <Text size="sm" c="muted" flex={1}>
                {t('common.endTime')}
              </Text>
            </Group>
            {times.map((slot, index) => {
              const periods = slot.periods.join('–')
              return (
                <Group key={periods} gap="space4" wrap="nowrap">
                  <Text fw={500} w={PERIODS_WIDTH}>
                    {periods}
                  </Text>
                  {FIELDS.map(({ field, label }) => (
                    <TextInput
                      key={field}
                      flex={1}
                      type="time"
                      required
                      {...form.getInputProps(`times.${index}.${field}`)}
                      value={slot[field]}
                      aria-label={t(label, { periods })}
                      onChange={(event) => setTime(index, field, event.target.value)}
                    />
                  ))}
                </Group>
              )
            })}
          </Stack>
        </Fieldset>
        <FormActions
          error={form.errors.root}
          mt="space6"
          busy={saving}
          start={
            custom && (
              <Button variant="subtle" disabled={saving} onClick={takeOfficial}>
                {t('settings.classTimes.useOfficialTimes')}
              </Button>
            )
          }
          onCancel={shown && form.reset}
          submitProps={{ disabled: !shown }}
        />
      </form>
    </>
  )
}
