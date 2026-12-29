import type { ReactNode } from 'react'
import { FileText, Globe } from 'lucide-react'
import { Button, Group, Loader, Text, VisuallyHidden } from '@mantine/core'
import { useScheduleQuery } from '@app/api/core-query'
import { useRecords } from '@app/api/records'
import { refresh } from '@app/api/sync-intents'
import { TitleRow } from '@app/components/TitleRow'
import { IconButton } from '@app/components/ui'
import { PlaceButton } from '@app/features/courses/PlaceButton'
import { ageText } from '@app/features/sync/sync-text'
import { t } from '@app/i18n'
import { shownDate } from '@app/lib/civil-date'
import { courseActions } from '@app/stores/course-actions'
import { attempt } from '@app/stores/notifications'
import { useSettings } from '@app/stores/settings'
import { useSyncProgress } from '@app/stores/sync'
import { useCoursePage } from './course-page'
import { LmsIcon } from './LmsIcon'
import styles from './lms.module.scss'

/** What Core reads for one course page. */
const COURSE_RUNS = ['lms.course', 'lms.assign']

interface RefreshCourseProps {
  lmsCourseId: number
}

/** Reads the course again, and says how far that is. Local data stays on
 * screen meanwhile; the whole course switches when Core commits it. */
function RefreshCourse({ lmsCourseId }: RefreshCourseProps) {
  const { locale } = useSettings()
  const { view, reader } = useCoursePage()
  const progress = useSyncProgress(COURSE_RUNS, String(lmsCourseId))
  // Read apart from the shared records: a sync marks a key read every few
  // seconds, which must not read every course again.
  const freshness = useRecords(['freshness'])?.freshness
  const updatedAt = freshness?.[`lms.course/${lmsCourseId}`]?.fetchedAt

  const progressText = () => {
    if (!progress) return undefined
    const { done, total } = progress
    const step =
      total === null
        ? t('lms.updatingThisCourse')
        : t('lms.updatingThisCourseDoneTotal', { done, total })
    if (!updatedAt) return step
    const age = ageText(updatedAt, view.now, locale)
    return `${t('lms.showingDataFromAge', { age })} · ${step}`
  }
  const updating = progressText()
  return (
    <>
      <VisuallyHidden role="status">{updating}</VisuallyHidden>
      <IconButton
        label={updating ?? t('common.refreshNow')}
        disabled={!updating && reader.opened?.kind === 'official'}
        // Not `disabled` while it runs: its tooltip is the progress.
        aria-disabled={updating ? true : undefined}
        onClick={updating ? undefined : () => refresh({ kind: 'course', lmsCourseId })}
      >
        {updating ? <Loader size={14} /> : <LmsIcon name="refresh" />}
      </IconButton>
    </>
  )
}

interface LmsHeaderProps {
  start?: ReactNode
}

/** The course's name, the pages it has at the school, and refreshing it. */
export function LmsHeader({ start }: LmsHeaderProps) {
  const { course, entry, lmsCourseId, view, reader } = useCoursePage()
  const placements = useScheduleQuery({ kind: 'workspaceOverview', term: '' }).value
    ?.placements
  const timetable = placements?.[course.id]?.timetable
  const { lmsUrl, syllabusUrl } = view.courseDetail ?? {}
  const selected = reader.opened?.id

  const restoreTimetable = () => attempt(courseActions.setOnTimetable(course.id, true))
  const openSyllabus = () =>
    reader.open({
      id: 'syllabus',
      title: t('common.syllabus'),
      kind: 'syllabus',
      url: syllabusUrl ?? undefined,
    })
  return (
    <TitleRow className={styles.lmsWorkspaceHeader}>
      {start}
      <div className={styles.lmsCourseIdentity}>
        <h1 title={course.title}>{course.title}</h1>
        <small>{course.code}</small>
      </div>
      {/* The course's own actions, on the title row's right. */}
      <Group gap="space1" wrap="nowrap" flex="none">
        {entry.date && (
          <Text size="sm" c="muted">
            {shownDate(entry.date)}{' '}
            {entry.startTime && `· ${entry.startTime}–${entry.endTime}`}
          </Text>
        )}
        {lmsUrl && (
          <PlaceButton
            icon={Globe}
            label="LMS"
            title={t('courses.openLms')}
            pressed={selected === `official:${lmsUrl}`}
            open={() => reader.openWebPage(lmsUrl, course.title)}
          />
        )}
        {syllabusUrl && (
          <PlaceButton
            icon={FileText}
            label={t('common.syllabus')}
            pressed={selected === 'syllabus'}
            open={openSyllabus}
          />
        )}
        {timetable?.kind === 'lms' && timetable.canRestore && (
          <Button variant="subtle" onClick={restoreTimetable}>
            {t('courses.restoreHiddenLmsQuarters')}
          </Button>
        )}
        {lmsCourseId !== undefined && <RefreshCourse lmsCourseId={lmsCourseId} />}
      </Group>
    </TitleRow>
  )
}
