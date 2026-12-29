import { useQuery } from '@tanstack/react-query'
import { Button, Select, Switch, Text } from '@mantine/core'
import { useScheduleQuery } from '@app/api/core-query'
import { desktopBridge } from '@app/api/desktop-bridge'
import { finderQuery } from '@app/api/finder-query'
import { deviceClient } from '@app/api/device-client'
import { useViewQuery } from '@app/api/view-query'
import type { FinderDepartment } from '@app/generated/persistence'
import { useClock } from '@app/hooks/use-clock'
import { t, type MessageKey } from '@app/i18n'
import { tokyoToday } from '@app/lib/clock'
import type { TermId } from '@app/lib/model'
import { useEditSettings, useSettings } from '@app/stores/settings'
import { useSharedRecords } from '@app/stores/shared-records'
import { LinkRow, Row, SettingsGroup, SettingsHeader } from './parts'
import { useSettingsPage } from './settings-page'
import { useStudyProfile, type StudyStage } from './use-study-profile'

const STAGES: { value: StudyStage; label: MessageKey }[] = [
  { value: 'unknown', label: 'settings.studyProfile.notSet' },
  { value: 'undergraduate', label: 'settings.studyProfile.undergraduate' },
  { value: 'master', label: 'settings.studyProfile.master' },
  { value: 'professional', label: 'settings.studyProfile.professionalDegree' },
  { value: 'doctoral', label: 'settings.studyProfile.doctoral' },
]

const YEARS_OFFERED = 10

/** The syllabus departments, named in the content language, as the course
 * finder lists them. */
function useDepartments(term: TermId): FinderDepartment[] {
  const { value } = useViewQuery(['finderDepartments', term], async () => {
    const { context, reads, seq } = await finderQuery({
      year: Number(term.slice(0, 4)),
      term,
      limit: 0,
    })
    return { value: context.departments, reads, seq }
  })
  return value ?? []
}

/** The year the school account suggests: offered, never saved unasked. The
 * cache keeps the year alone, nothing else of the account. */
const useSuggestedYear = () =>
  useQuery(
    {
      queryKey: ['suggestedAdmissionYear'],
      queryFn: async () =>
        (await desktopBridge.schoolCredentialStatus()).suggestedAdmissionYear ?? null,
      staleTime: 0,
    },
    deviceClient
  ).data

/** The entry years to choose from, newest first, `chosen` always among them. */
function useEntryYears(selectedYear: number, chosen: number | undefined) {
  const today = tokyoToday(useClock())
  const index = useScheduleQuery({ kind: 'academicYears', date: today, selectedYear })
  const newest = (index.value?.currentYear ?? selectedYear) + 1
  const years = Array.from({ length: YEARS_OFFERED }, (_, back) => newest - back)
  if (chosen && !years.includes(chosen)) years.push(chosen)
  return years.sort((a, b) => b - a)
}

export function StudyProfileSettings() {
  const { departmentId, notifications } = useSettings()
  const { edit, set } = useEditSettings()
  const { academicProfile, selectedTerm } = useSharedRecords()
  const { openSection } = useSettingsPage()
  const departments = useDepartments(selectedTerm)
  const suggestedYear = useSuggestedYear()
  const profile = useStudyProfile()
  const years = useEntryYears(Number(selectedTerm.slice(0, 4)), profile.admissionYear)

  const department = departments.find((entry) => entry.id === departmentId)
  const departmentOptions = [
    { value: '', label: t('settings.studyProfile.notSelected') },
    ...departments.map(({ id, name }) => ({ value: id, label: name })),
  ]
  const yearOptions = [
    { value: '', label: t('settings.studyProfile.notSet') },
    ...years.map((year) => ({
      value: String(year),
      label: t('settings.dataUpdates.yearEntry', { year }),
    })),
  ]
  const offeredYear = !profile.admissionYear && !profile.saving && suggestedYear

  return (
    <>
      <SettingsHeader title="settings.academicCalendar.study" />
      <SettingsGroup>
        <Row id="department" title="settings.main.department">
          <Select
            value={department?.id ?? ''}
            onChange={(id) => set('departmentId', id || undefined)}
            data={departmentOptions}
          />
        </Row>
        <Row
          id="admission-year"
          title="settings.main.admissionYear"
          hint={
            offeredYear && (
              <Button
                variant="subtle"
                onClick={(event) => {
                  // Inside the row's label: the click is the button's alone.
                  event.preventDefault()
                  profile.chooseYear(offeredYear)
                }}
              >
                {t('settings.studyProfile.useDetectedYear', { year: offeredYear })}
              </Button>
            )
          }
        >
          <Select
            disabled={profile.saving}
            value={String(profile.admissionYear ?? '')}
            onChange={(year) => profile.chooseYear(year ? Number(year) : undefined)}
            data={yearOptions}
          />
        </Row>
        <Row id="study-stages" title="settings.studyProfile.degreeProgramme">
          <Select
            disabled={profile.saving}
            aria-label={t('settings.studyProfile.degreeProgramme')}
            value={profile.stage}
            onChange={(stage) => profile.chooseStage(stage as StudyStage)}
            data={STAGES.map(({ value, label }) => ({ value, label: t(label) }))}
          />
        </Row>
        {profile.error && (
          <Text size="sm" c="danger" role="alert" mt="space4">
            {profile.error}
          </Text>
        )}
      </SettingsGroup>
      <SettingsGroup>
        {/* What counts as an exam shapes the exam lists, not only their
            reminders, so it lives with the study settings. */}
        <Row
          id="quizzes"
          title="settings.main.countQuizzesAsExams"
          hint={t('settings.main.quizzesAppearInUpcomingExams')}
        >
          <Switch
            checked={notifications.quizzes}
            onChange={({ currentTarget: { checked } }) =>
              edit((draft) => {
                draft.notifications.quizzes = checked
              })
            }
          />
        </Row>
        <LinkRow
          id="calendar"
          title="settings.academicCalendar.academicCalendar"
          open={() => openSection('calendar')}
        />
        <LinkRow
          id="class-times"
          title="settings.classTimes.title"
          hint={t(
            academicProfile.teachingPeriods
              ? 'settings.classTimes.customTimes'
              : 'settings.classTimes.officialTimes'
          )}
          open={() => openSection('class-times')}
        />
      </SettingsGroup>
    </>
  )
}
