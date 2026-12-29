import { Badge, Button, Group } from '@mantine/core'
import { RefreshCw } from 'lucide-react'
import { refresh } from '@app/api/sync-intents'
import { SyncRing, progressLabel } from '@app/components/PullRing'
import { confirmAction } from '@app/components/confirm'
import { IconButton } from '@app/components/ui'
import { t } from '@app/i18n'
import { courseActions } from '@app/stores/course-actions'
import { courseEditors } from '@app/stores/course-editors'
import { eventActions } from '@app/stores/event-actions'
import { attempt } from '@app/stores/notifications'
import { useSharedRecords } from '@app/stores/shared-records'
import { useSyncProgress } from '@app/stores/sync'
import { TimetableMenu } from './TimetableMenu'
import { YearQuarterPicker } from './YearQuarterPicker'
import { usePlanner } from './use-planner'

/** Reads again what the grid is drawn from: LMS quarter grids and 教務
 * registrations. */
function RefreshTimetable() {
  // 教務 pages share one run, so a registrations read shows with the others.
  const progress = useSyncProgress(['lms.enrolment', 'kyomu.page'])
  const label = t('courses.refreshTimetable')
  return (
    <IconButton
      variant="tool"
      label={progress ? progressLabel(progress) : label}
      aria-label={label}
      disabled={progress !== null}
      onClick={() => refresh({ kind: 'timetable' })}
    >
      {progress ? <SyncRing progress={progress} /> : <RefreshCw aria-hidden />}
    </IconButton>
  )
}

/** The quarter shown, and what is done to it now and then. What is in it, its
 * credits and its registration are beside the grid. */
export function TimetableBar() {
  const { term, overview, planning, selectTerm, openCourse } = usePlanner()
  const { events, terms } = useSharedRecords()
  const conflictCount = planning?.conflictCount ?? 0
  const carryOver = planning?.carryOver
  const empty =
    !overview.termCourseIds.length && !events.some((event) => event.termId === term)

  const openFirstConflict = () => {
    const first = planning?.conflicts[0]
    if (first) openCourse(first.courseId, 'list')
  }
  const removeQuarter = async () => {
    const confirmed = await confirmAction(
      t('courses.removeEmptyQuarterConfirm', { term: term.replace('-', ' ') }),
      t('common.remove')
    )
    if (confirmed) attempt(courseActions.removeTerm(term))
  }

  return (
    <Group variant="bar" wrap="nowrap" data-timetable-bar>
      <YearQuarterPicker
        terms={overview.allTerms}
        selected={term}
        current={overview.currentTerm}
        onSelect={selectTerm}
      />
      <Group gap="space3" wrap="nowrap" ml="auto" miw={0}>
        {conflictCount > 0 && (
          <Badge
            component="button"
            color="danger"
            data-conflicts
            title={t('courses.showTheFirstConflict')}
            onClick={openFirstConflict}
          >
            {t('courses.conflictsCount', { count: conflictCount })}
          </Badge>
        )}
        {empty && terms?.includes(term) && (
          <Button variant="light" color="danger" onClick={removeQuarter}>
            {t('courses.removeEmptyQuarter')}
          </Button>
        )}
        {carryOver && (
          <Button
            variant="subtle"
            onClick={() =>
              attempt(
                eventActions.copy(carryOver.termId, term),
                t('app.weeklyEventsCopied')
              )
            }
          >
            {t('courses.copyCountWeeklyEventsFrom', {
              count: carryOver.count,
              term: carryOver.termId.replace('-', ' '),
            })}
          </Button>
        )}
        <Group variant="tools">
          <RefreshTimetable />
          <TimetableMenu
            term={term}
            available={overview.term === term && overview.range !== null}
            addEvent={() => courseEditors.editEvent({ term })}
          />
        </Group>
      </Group>
    </Group>
  )
}
