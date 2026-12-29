import { CalendarDays } from 'lucide-react'
import { useState } from 'react'
import { Button, DataList, EmptyState, Select, Text } from '@mantine/core'
import { useScheduleQuery, type ImportantDateView } from '@app/api/core-query'
import { refresh } from '@app/api/sync-intents'
import { Notice } from '@app/components/ui'
import { labelText } from '@app/features/sync/sync-text'
import { useClock } from '@app/hooks/use-clock'
import { t } from '@app/i18n'
import { formatDay } from '@app/lib/civil-date'
import { tokyoToday } from '@app/lib/clock'
import { useSettings } from '@app/stores/settings'
import { useSharedRecords } from '@app/stores/shared-records'
import { useSync } from '@app/stores/sync'
import { ClassDays } from './ClassDays'
import { SettingsGroup, SettingsHeader } from './parts'
import { QuarterSettings } from './QuarterSettings'
import { useSettingsPage } from './settings-page'
import { useSubscriptionViews } from './subscription-status'

export function AcademicCalendarSettings() {
  const { selectedTerm } = useSharedRecords()
  const { openSection } = useSettingsPage()
  const today = tokyoToday(useClock())
  const subscription = useSubscriptionViews().value?.calendar
  const [chosenYear, setChosenYear] = useState<number>()
  const followedYear = subscription?.year ?? Number(selectedTerm.slice(0, 4))
  const year = chosenYear ?? followedYear
  const calendar = useScheduleQuery({ kind: 'academicYear', year }).value ?? {
    year,
    quarters: [],
    days: [],
    importantDates: [],
    published: false,
  }
  const yearIndex = useScheduleQuery({
    kind: 'academicYears',
    date: today,
    selectedYear: year,
  }).value

  const years = [...new Set(yearIndex?.years ?? [followedYear, year])].sort(
    (a, b) => b - a
  )
  const yearOptions = years.map((item) => ({
    value: String(item),
    label: t('timetable.academicYear', { year: item }),
  }))

  return (
    <>
      <SettingsHeader
        back={{
          title: 'settings.academicCalendar.study',
          open: () => openSection('study'),
        }}
        title="settings.academicCalendar.academicCalendar"
        actions={
          years.length > 1 && (
            <Select
              aria-label={t('common.academicYear')}
              value={String(year)}
              onChange={(value) => setChosenYear(Number(value))}
              data={yearOptions}
            />
          )
        }
      />
      <CalendarStatus
        year={year}
        followed={year === followedYear}
        published={calendar.published}
      />
      <QuarterSettings key={`quarters-${year}`} calendar={calendar} />
      <ClassDays key={`days-${year}`} days={calendar.days} />
      <ImportantDates dates={calendar.importantDates} />
    </>
  )
}

interface CalendarStatusProps {
  year: number
  /** The official data covers this year. */
  followed: boolean
  published: boolean
}

/** Only problems are worth a line; a healthy official calendar says nothing. */
function CalendarStatus({ year, followed, published }: CalendarStatusProps) {
  // Core decides the calendar's status; the button follows its check.
  const { references } = useSync()
  const state = references.find((row) => row.kind === 'calendar')?.status.state

  if (!followed)
    return (
      !published && (
        <Notice tone="neutral" mb="space6">
          {t('settings.academicCalendar.noOfficialCalendarSavedFor', { year })}
        </Notice>
      )
    )

  const checking = state?.kind === 'checking'
  const checkButton = (
    <Button
      variant="subtle"
      size="compact-xs"
      disabled={checking}
      onClick={() => refresh({ kind: 'references' })}
    >
      {checking
        ? t('settings.academicCalendar.checking')
        : t('settings.academicCalendar.checkNow')}
    </Button>
  )
  if (state?.kind === 'failed')
    return (
      <Notice tone="danger" role="status" mb="space6" action={checkButton}>
        {t('settings.academicCalendar.couldNotUpdateTheOfficial')}{' '}
        <Text component="span" size="xs" c="muted">
          {labelText(state.failure.reason)}
        </Text>
      </Notice>
    )
  if (published || state?.kind === 'off') return null
  return (
    <Notice tone="warn" role="status" mb="space6" action={checkButton}>
      {state?.kind === 'current'
        ? t('settings.academicCalendar.theOfficialCalendarForYear', { year })
        : t('settings.academicCalendar.theOfficialCalendarHasNot')}
    </Notice>
  )
}

interface ImportantDatesProps {
  dates: ImportantDateView[]
}

function ImportantDates({ dates }: ImportantDatesProps) {
  const { locale } = useSettings()
  return (
    <SettingsGroup id="important-dates" title="today.importantDates">
      {dates.length === 0 ? (
        <EmptyState
          size="sm"
          icon={<CalendarDays />}
          description={t('settings.academicCalendar.noImportantDatesForThis')}
        />
      ) : (
        <DataList>
          {dates.map(({ id, startDate, endDate, label, category }) => (
            <DataList.Item key={id}>
              <DataList.ItemLabel>
                <time dateTime={startDate}>
                  {formatDay(startDate, locale)}
                  {endDate !== startDate && ` – ${formatDay(endDate, locale)}`}
                </time>
              </DataList.ItemLabel>
              <DataList.ItemValue>{label || category}</DataList.ItemValue>
            </DataList.Item>
          ))}
        </DataList>
      )}
    </SettingsGroup>
  )
}
