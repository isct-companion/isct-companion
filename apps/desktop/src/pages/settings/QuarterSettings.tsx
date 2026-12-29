import { useState } from 'react'
import { Button, Paper, SimpleGrid, Text, TextInput } from '@mantine/core'
import { isNotEmpty, useForm } from '@mantine/form'
import type { AcademicYearCalendar } from '@app/api/core-query'
import { confirmAction } from '@app/components/confirm'
import type { AcademicYearConfig } from '@app/generated/persistence'
import { focusFirstError, useFormGuard } from '@app/hooks/use-submission-guard'
import { t } from '@app/i18n'
import { formatDay } from '@app/lib/civil-date'
import type { AcademicProfile } from '@app/lib/model'
import { calendarActions } from '@app/stores/calendar-actions'
import { notify } from '@app/stores/notifications'
import { useSettings } from '@app/stores/settings'
import { useSharedRecords } from '@app/stores/shared-records'
import { InlineEditor, SettingsGroup } from './parts'
import styles from './settings.module.scss'

const QUARTERS = ['1Q', '2Q', '3Q', '4Q'] as const
type Starts = AcademicYearConfig['quarterStarts']

interface QuarterSettingsProps {
  calendar: AcademicYearCalendar
}

/** One academic year's quarters. A year has either the official dates or
 * four starts of the person's own, so they are edited together. */
export function QuarterSettings({ calendar: { year, quarters } }: QuarterSettingsProps) {
  const { locale } = useSettings()
  const { academicProfile: profile } = useSharedRecords()
  const [editing, setEditing] = useState<{
    shown: AcademicProfile
    first: keyof Starts
  }>()
  const required = isNotEmpty(t('forms.required'))
  const form = useForm<Starts>({
    initialValues: { '1Q': '', '2Q': '', '3Q': '', '4Q': '' },
    validate: {
      '1Q': required,
      '2Q': required,
      '3Q': required,
      '4Q': required,
    },
  })
  const run = useFormGuard(form)
  const saving = form.submitting
  const own = profile.years.find((row) => row.academicYear === year)

  const edit = (quarter: keyof Starts) => {
    if (editing) {
      form.getInputNode(quarter)?.focus()
      return
    }
    const official = (id: keyof Starts) =>
      quarters.find((row) => row.quarter === id)?.from ?? ''
    form.setValues(
      own?.quarterStarts ?? {
        '1Q': official('1Q'),
        '2Q': official('2Q'),
        '3Q': official('3Q'),
        '4Q': official('4Q'),
      }
    )
    setEditing({ shown: profile, first: quarter })
  }
  /** Without `starts` the year follows the official calendar again. */
  const store = async (starts?: Starts) => {
    if (!editing) return
    await run(async () => {
      const { shown } = editing
      const others = shown.years.filter((row) => row.academicYear !== year)
      await calendarActions.saveProfile(shown, {
        ...shown,
        years: starts
          ? [...others, { academicYear: year, quarterStarts: starts }]
          : others,
      })
      setEditing(undefined)
      notify.info(t('settings.academicCalendar.calendarSaved'))
    })
  }
  const takeOfficial = async () => {
    const confirmed = await confirmAction(
      t('settings.academicCalendar.useOfficialConfirm', {
        date: t('timetable.academicYear', { year }),
      }),
      t('settings.academicCalendar.useOfficial')
    )
    if (confirmed) await store()
  }

  return (
    <SettingsGroup title="settings.academicCalendar.quarters">
      {/* By the pane's width: two rows of two in a narrow one. */}
      <SimpleGrid
        type="container"
        cols={{ base: 2, '560px': 4 }}
        spacing="space4"
        pt="space3"
        data-setting="quarters"
      >
        {quarters.map(({ quarter, from, to, origin }) => (
          <Paper
            key={quarter}
            component="button"
            type="button"
            withBorder
            radius="sm"
            p="space5"
            ta="start"
            className={styles.quarter}
            aria-expanded={editing !== undefined}
            onClick={() => edit(quarter)}
          >
            <Text size="sm" fw={600}>
              {quarter}
            </Text>
            <Text size="sm">
              {formatDay(from, locale)} – {formatDay(to, locale)}
            </Text>
            {origin === 'own' && (
              <Text size="xs" c="muted">
                {t('settings.academicCalendar.setByYou')}
              </Text>
            )}
          </Paper>
        ))}
      </SimpleGrid>
      {!editing && quarters.length === 0 && (
        <Button variant="subtle" onClick={() => edit('1Q')}>
          ＋ {t('settings.academicCalendar.setQuarterStarts')}
        </Button>
      )}
      {editing && (
        <InlineEditor
          saving={saving}
          error={form.errors.root}
          onSubmit={form.onSubmit((starts) => store(starts), focusFirstError)}
          onCancel={() => setEditing(undefined)}
          secondary={
            own && (
              <Button
                variant="subtle"
                disabled={saving}
                onClick={() => void takeOfficial()}
              >
                {t('settings.academicCalendar.useOfficial')}
              </Button>
            )
          }
        >
          <Text size="sm" c="muted">
            {t('settings.academicCalendar.quarterStartsReplaceOfficial')}
          </Text>
          <SimpleGrid cols={2} spacing="space6" verticalSpacing="space5">
            {QUARTERS.map((quarter) => (
              <TextInput
                key={quarter}
                label={quarter}
                required
                type="date"
                name={quarter}
                autoFocus={quarter === editing.first}
                disabled={saving}
                {...form.getInputProps(quarter)}
              />
            ))}
          </SimpleGrid>
        </InlineEditor>
      )}
    </SettingsGroup>
  )
}
