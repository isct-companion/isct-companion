import { useState } from 'react'
import { CalendarDays, Files } from 'lucide-react'
import { Button, Group } from '@mantine/core'
import { SearchInput } from '@app/components/ui'
import { PlaceButton } from '@app/features/courses/PlaceButton'
import { useOpenPage } from '@app/features/navigation'
import { t } from '@app/i18n'
import { useCoursePage } from './course-page'
import { LessonDatesDialog } from './LessonDatesDialog'
import type { OutlineState } from './use-outline-reading'
import styles from './lms.module.scss'

interface OutlineBarProps {
  state: OutlineState
}

/** Searching the course, folding its sections, its class days and its past
 * exams. */
export function OutlineBar({ state }: OutlineBarProps) {
  const { course, view } = useCoursePage()
  const { openPastExams } = useOpenPage()
  const [editingDates, setEditingDates] = useState(false)
  const { folded, setFolded } = state
  const foldOrUnfold = () =>
    setFolded(folded.length ? [] : view.sections.map((s) => `section:${s.id}`))
  return (
    <Group
      className={styles.lmsCourseBar}
      gap="space2"
      wrap="nowrap"
      px="space6"
      py="space5"
    >
      <SearchInput
        flex={1}
        aria-label={t('lms.searchCourseContent')}
        placeholder={t('lms.searchThisCourse')}
        value={state.query}
        onChange={state.setQuery}
      />
      {!view.lessons.length && (
        <Button variant="subtle" onClick={foldOrUnfold}>
          {t(folded.length ? 'lms.expandAll' : 'lms.collapseAll')}
        </Button>
      )}
      {view.content && (
        <>
          <PlaceButton
            icon={CalendarDays}
            label={t('lessonDates.title')}
            pressed={editingDates}
            open={() => setEditingDates(true)}
          />
          <LessonDatesDialog
            opened={editingDates}
            onClose={() => setEditingDates(false)}
          />
        </>
      )}
      <PlaceButton
        icon={Files}
        label={t('examShare.title')}
        title={t('courses.openInPastExams')}
        leaves
        open={() => openPastExams(course.id)}
      />
    </Group>
  )
}
