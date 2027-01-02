import { CalendarDays } from 'lucide-react'
import { Fragment, useState } from 'react'
import {
  Button,
  EmptyState,
  NavLink,
  Select,
  SimpleGrid,
  Stack,
  Text,
  TextInput,
} from '@mantine/core'
import { isNotEmpty, useForm } from '@mantine/form'
import type { CalendarDayView, CalendarOrigin } from '@app/api/core-query'
import { confirmAction } from '@app/components/confirm'
import type { CalendarExceptionDraft, EditedRow } from '@app/generated/persistence'
import { useClock } from '@app/hooks/use-clock'
import { focusFirstError } from '@app/hooks/use-submission-guard'
import { t, type MessageKey } from '@app/i18n'
import { formatDay, formatJst, isCivilDate } from '@app/lib/civil-date'
import { tokyoToday } from '@app/lib/clock'
import { editedRow } from '@app/lib/workspace-intents'
import { calendarActions } from '@app/stores/calendar-actions'
import { notify } from '@app/stores/notifications'
import { useSettings, type Settings } from '@app/stores/settings'
import { InlineEditor, SettingsGroup } from './parts'

type Locale = Settings['locale']

const BLANK: CalendarExceptionDraft = {
  date: '',
  type: 'no-class',
  replacementDay: undefined,
  label: '',
}
/** Official rows need no mark; only personal and estimated ones say so. */
const ORIGIN_NOTE: Partial<Record<CalendarOrigin, MessageKey>> = {
  changed: 'settings.academicCalendar.changedByYou',
  own: 'settings.academicCalendar.addedByYou',
  estimated: 'settings.academicCalendar.estimated',
}
const DAY_TYPES: Record<Exclude<CalendarDayView['type'], 'replacement'>, MessageKey> = {
  holiday: 'common.holiday',
  break: 'settings.academicCalendar.break',
  'no-class': 'settings.academicCalendar.noClasses',
}
const TYPE_CHOICES: { value: CalendarExceptionDraft['type']; label: MessageKey }[] = [
  { value: 'no-class', label: 'settings.academicCalendar.noClasses' },
  { value: 'replacement', label: 'settings.academicCalendar.anotherDaysTimetable' },
  { value: 'break', label: 'settings.academicCalendar.break' },
]
const CLASS_WEEKDAYS = [1, 2, 3, 4, 5, 6]

/** 1 = Monday … 7 = Sunday; 2024-01-01 was a Monday. */
const weekdayName = (day: number, locale: Locale) =>
  formatJst(new Date(Date.UTC(2024, 0, day)), locale, { weekday: 'long' })

const describeDay = (day: CalendarDayView, locale: Locale) => {
  const note = ORIGIN_NOTE[day.origin]
  const what =
    day.type === 'replacement'
      ? t('settings.academicCalendar.weekdayTimetable', {
          weekday: weekdayName(day.replacementDay || 1, locale),
        })
      : t(DAY_TYPES[day.type])
  return [
    what,
    note && t(note),
    day.official &&
      t('settings.academicCalendar.officialLabel', { label: day.official.label }),
  ]
    .filter(Boolean)
    .join(' · ')
}

const draftOf = (day: CalendarDayView): CalendarExceptionDraft => {
  const { type, replacementDay, label } = day.exception ?? day
  return {
    date: day.date,
    type: type === 'holiday' ? 'no-class' : type,
    replacementDay,
    label,
  }
}

/** Names what an open editor edits: the person's own row, or the official day
 * it would change. */
const editorKey = (day: CalendarDayView) => day.exception?.id ?? day.date

interface ClassDaysProps {
  days: CalendarDayView[]
}

/** One academic year's holidays, breaks and make-up days, with their editor. */
export function ClassDays({ days }: ClassDaysProps) {
  const { locale } = useSettings()
  const today = tokyoToday(useClock())
  /** An `editorKey`, or `new` for a day being added. */
  const [editing, setEditing] = useState<string>()
  const [showPast, setShowPast] = useState(false)

  const pastCount = days.filter((day) => day.date < today).length
  const rows = days
    .map((day) => ({
      day,
      key: editorKey(day),
      open: editing === editorKey(day),
      description: describeDay(day, locale),
    }))
    // A past day being edited stays: folding it away would drop the draft.
    .filter(({ day, open }) => showPast || open || day.date >= today)

  const close = () => setEditing(undefined)

  return (
    <SettingsGroup id="days" title="settings.academicCalendar.classDays">
      <Button
        variant="subtle"
        mb="space2"
        disabled={editing === 'new'}
        onClick={() => setEditing('new')}
      >
        ＋ {t('settings.academicCalendar.addADay')}
      </Button>
      {editing === 'new' && <ClassDayEditor close={close} />}
      <Stack gap={0}>
        {days.length === 0 && (
          <EmptyState
            size="sm"
            icon={<CalendarDays />}
            description={t('settings.academicCalendar.noHolidaysOrMakeUp')}
          />
        )}
        {pastCount > 0 && (
          <Button
            variant="subtle"
            mr="auto"
            mb="space2"
            onClick={() => setShowPast(!showPast)}
          >
            {showPast
              ? t('settings.academicCalendar.hidePastDays')
              : t('settings.academicCalendar.showPastDays')}
          </Button>
        )}
        {rows.map(({ day, key, open, description }) => (
          <Fragment key={day.date}>
            <NavLink
              component="button"
              leftSection={
                <Text
                  component="time"
                  dateTime={day.date}
                  display="block"
                  w={112}
                  size="sm"
                  lh="inherit"
                  c="muted"
                  style={{ fontVariantNumeric: 'tabular-nums' }}
                >
                  {formatDay(day.date, locale, { weekday: 'short' })}
                </Text>
              }
              label={day.label}
              description={description}
              active={open}
              aria-expanded={open}
              onClick={() => setEditing(open ? undefined : key)}
            />
            {open && <ClassDayEditor day={day} close={close} />}
          </Fragment>
        ))}
      </Stack>
    </SettingsGroup>
  )
}

interface ClassDayEditorProps {
  /** Absent for a day being added. */
  day?: CalendarDayView
  close: () => void
}

function ClassDayEditor({ day, close }: ClassDayEditorProps) {
  const { locale } = useSettings()
  // The row as the editor opened on it: Core refuses one changed since.
  const [row] = useState(() => day?.exception && editedRow(day.exception))
  const form = useForm<CalendarExceptionDraft>({
    initialValues: day ? draftOf(day) : BLANK,
    validate: {
      // The calendar editor has always rejected years below 0100.
      date: (date) => (!isCivilDate(date) || date < '0100-01-01') && t('forms.required'),
      replacementDay: (weekday, { type }) =>
        type === 'replacement' && !weekday && t('forms.required'),
      label: isNotEmpty(t('forms.required')),
    },
  })
  const draft = form.values
  const revertsChange = day?.origin === 'changed'

  const chooseType = (type: CalendarExceptionDraft['type']) =>
    form.setValues({
      type,
      replacementDay: type === 'replacement' ? draft.replacementDay || 1 : undefined,
    })

  const save = async ({ replacementDay, ...values }: CalendarExceptionDraft) => {
    try {
      await calendarActions.saveDay(
        {
          ...values,
          label: values.label.trim(),
          replacementDay: values.type === 'replacement' ? replacementDay : undefined,
        },
        row
      )
      close()
      notify.info(t('settings.academicCalendar.calendarSaved'))
    } catch (error) {
      notify.error(error)
    }
  }

  const remove = async (exception: EditedRow) => {
    const { date, label } = draft
    const confirmed = await confirmAction(
      revertsChange
        ? t('settings.academicCalendar.useOfficialConfirm', { date })
        : t('settings.academicCalendar.deleteDayConfirm', { date, label }),
      revertsChange ? t('settings.academicCalendar.useOfficial') : t('common.delete')
    )
    if (!confirmed) return
    try {
      await calendarActions.removeDay(exception)
      close()
    } catch (error) {
      notify.error(error)
    }
  }

  return (
    <InlineEditor
      saving={form.submitting}
      onSubmit={form.onSubmit(save, focusFirstError)}
      onCancel={close}
      secondary={
        row && (
          <Button
            variant="subtle"
            color={revertsChange ? undefined : 'danger'}
            disabled={form.submitting}
            onClick={() => void remove(row)}
          >
            {revertsChange
              ? t('settings.academicCalendar.useOfficial')
              : t('common.delete')}
          </Button>
        )
      }
    >
      <SimpleGrid cols={2} spacing="space6" verticalSpacing="space5">
        <TextInput
          label={t('common.date')}
          required
          type="date"
          // The official day's own date; only a day of the person's own moves.
          disabled={day !== undefined && day.origin !== 'own'}
          {...form.getInputProps('date')}
        />
        <Select
          label={t('settings.academicCalendar.whatHappens')}
          {...form.getInputProps('type')}
          onChange={(type) => chooseType(type as CalendarExceptionDraft['type'])}
          data={TYPE_CHOICES.map(({ value, label }) => ({ value, label: t(label) }))}
        />
        {draft.type === 'replacement' && (
          <Select
            label={t('settings.academicCalendar.useTheTimetableOf')}
            {...form.getInputProps('replacementDay')}
            value={String(draft.replacementDay ?? '')}
            onChange={(weekday) => form.setFieldValue('replacementDay', Number(weekday))}
            data={CLASS_WEEKDAYS.map((weekday) => ({
              value: String(weekday),
              label: weekdayName(weekday, locale),
            }))}
          />
        )}
      </SimpleGrid>
      <TextInput
        label={t('settings.academicCalendar.name')}
        required
        placeholder={t('settings.academicCalendar.exampleName')}
        {...form.getInputProps('label')}
      />
    </InlineEditor>
  )
}
