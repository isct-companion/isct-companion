import { BookOpen, CalendarClock, RefreshCw } from 'lucide-react'
import {
  ActionIcon,
  Box,
  EmptyState,
  Group,
  ScrollArea,
  Space,
  Stack,
  Text,
  Title,
  Tooltip,
} from '@mantine/core'
import clsx from 'clsx'
import { useState, type ReactNode } from 'react'
import { TitleRow } from '@app/components/TitleRow'
import { PlaceButton } from '@app/features/courses/PlaceButton'
import { ExamCards } from '@app/features/exams/ExamCards'
import { useOpenPage } from '@app/features/navigation'
import { SessionReviewNotice } from '@app/features/session-review/SessionReviewNotice'
import { t } from '@app/i18n'
import { SubjectPapers } from './SubjectPapers'
import type { CourseCard } from './course-cards'
import { refreshSubject, type PapersSource } from './exam-queries'
import type { ExamIndexState } from './use-exam-index'
import styles from './exams-page.module.scss'

interface CourseDetailsProps {
  index: ExamIndexState
}

/** The chosen course beside the list: its exams, then its past papers. */
export function CourseDetails({ index }: CourseDetailsProps) {
  const { selected, entering, entered } = index
  return (
    <Stack
      variant="column"
      gap={0}
      className={clsx(styles.courseDetails, entering && styles.entering)}
      onAnimationEnd={(event) => {
        if (event.target === event.currentTarget) entered()
      }}
    >
      <TitleRow>{selected && <CourseTitle card={selected} />}</TitleRow>
      {/* An exam moved onto another class leaves the list until the person
          decides, and this says where it went. */}
      <SessionReviewNotice mx="space10" mt="space5" />
      {selected ? (
        <ScrollArea flex={1} mih={0} scrollbars="y">
          <CourseSections key={selected.id} index={index} card={selected} />
        </ScrollArea>
      ) : (
        <EmptyState icon={<CalendarClock />} description={t('examShare.selectCourse')} />
      )}
    </Stack>
  )
}

interface CourseTitleProps {
  card: CourseCard
}

function CourseTitle({ card }: CourseTitleProps) {
  const { openLecture } = useOpenPage()
  const { courseId, title, code, instructor } = card
  return (
    <>
      <h1>{title}</h1>
      <Text size="sm" c="muted" truncate>
        {[code, instructor].filter(Boolean).join(' · ')}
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
  )
}

interface CourseSectionsProps {
  index: ExamIndexState
  card: CourseCard
}

function CourseSections({ index, card }: CourseSectionsProps) {
  const { title, exams, papers } = card
  return (
    <Stack gap="space8" mx="space10" my="spaceCard">
      {exams.length > 0 && (
        <Section heading={t('common.exams')}>
          <ExamCards exams={exams} courseTitle={title} />
        </Section>
      )}
      {index.connected && papers && (
        <Section heading={t('examShare.title')} tool={<RefreshPapers source={papers} />}>
          <SubjectPapers papersKey={papers.key} state={index.selectedPapers} />
        </Section>
      )}
    </Stack>
  )
}

interface SectionProps {
  heading: string
  tool?: ReactNode
  children: ReactNode
}

function Section({ heading, tool, children }: SectionProps) {
  return (
    <Box component="section" aria-label={heading}>
      <Group justify="space-between" mb="space4">
        <Title order={2} size="h4">
          {heading}
        </Title>
        {tool}
      </Group>
      {children}
    </Box>
  )
}

interface RefreshPapersProps {
  source: PapersSource
}

/** The list shows what this device read within the day; this asks the site. */
function RefreshPapers({ source }: RefreshPapersProps) {
  const [busy, setBusy] = useState(false)
  const refresh = async () => {
    setBusy(true)
    await refreshSubject(source)
    setBusy(false)
  }
  return (
    <Tooltip label={t('courses.refresh')}>
      <ActionIcon
        aria-label={t('courses.refresh')}
        loading={busy}
        onClick={() => void refresh()}
      >
        <RefreshCw size={14} aria-hidden />
      </ActionIcon>
    </Tooltip>
  )
}
