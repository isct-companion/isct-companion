import { BookOpen, CalendarClock } from 'lucide-react'
import { Box, EmptyState, ScrollArea, Space, Stack, Text } from '@mantine/core'
import clsx from 'clsx'
import { PlaceButton } from '@app/features/courses/PlaceButton'
import { examKindLabel } from '@app/features/exams/ExamCards'
import { ExamEditor } from '@app/features/exams/ExamEditor'
import { useOpenPage } from '@app/features/navigation'
import { TitleRow } from '@app/components/TitleRow'
import { t } from '@app/i18n'
import type { ExamView } from '@app/generated/persistence'
import styles from './exams-page.module.scss'

interface ExamDetailsProps {
  exam?: ExamView
  /** A paper is open in its place. */
  hidden: boolean
  /** Chosen from the list just now: only this pane moves. */
  entering: boolean
  onEntered: () => void
  onRemoved: () => void
}

/** The chosen exam's schedule and course link, beside the list. It stays
 * mounted under an open paper, so an edit in progress survives reading one. */
export function ExamDetails({
  exam,
  hidden,
  entering,
  onEntered,
  onRemoved,
}: ExamDetailsProps) {
  const { openLecture } = useOpenPage()
  const courseId = exam?.courseId
  return (
    <Stack
      variant="column"
      gap={0}
      className={clsx(styles.myExamDetails, entering && styles.entering)}
      hidden={hidden}
      display={hidden ? 'none' : undefined}
      onAnimationEnd={(event) => {
        if (event.target === event.currentTarget) onEntered()
      }}
    >
      <TitleRow>
        {exam && (
          <>
            <h1>{exam.title || exam.code}</h1>
            <Text size="sm" c="muted" truncate>
              {exam.code} · {exam.term.replace('-', ' ')} · {examKindLabel(exam)}
            </Text>
            <Space flex={1} />
            {courseId && (
              <PlaceButton
                icon={BookOpen}
                label={t('common.lectures')}
                title={t('courses.openInLectures')}
                leaves
                open={() => openLecture(courseId)}
              />
            )}
          </>
        )}
      </TitleRow>
      {exam ? (
        <ScrollArea flex={1} mih={0} scrollbars="y">
          <Box mx="space10" my="spaceCard" maw={560}>
            <ExamEditor key={exam.key} exam={exam} onRemoved={onRemoved} />
          </Box>
        </ScrollArea>
      ) : (
        <EmptyState
          icon={<CalendarClock />}
          description={t('lectures.selectAnExamToEdit')}
        />
      )}
    </Stack>
  )
}
