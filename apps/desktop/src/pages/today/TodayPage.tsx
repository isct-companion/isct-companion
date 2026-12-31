import { Box, Group, NavLink, Paper, Space, Stack, Text } from '@mantine/core'
import { ScrollColumn } from '@app/components/ScrollColumn'
import { TitleRow } from '@app/components/TitleRow'
import { t, type MessageKey } from '@app/i18n'
import { ErrorBanner } from '@app/components/ui'
import { formatJst } from '@app/lib/civil-date'
import { AnnouncementBanners } from '@app/features/announcements/AnnouncementBanners'
import { useOpenPage } from '@app/features/navigation'
import { SessionReviewNotice } from '@app/features/session-review/SessionReviewNotice'
import type { AgendaDayKind, ExamView } from '@app/generated/persistence'
import { useScheduleQuery, type ImportantDateView } from '@app/api/core-query'
import { useSettings } from '@app/stores/settings'
import { useTodayAgenda } from './use-today-agenda'
import { TodayAgenda } from './TodayAgenda'
import { TodayAssignments } from './TodayAssignments'
import { TodayNotices } from './TodayNotices'
import styles from './today.module.scss'

const DAY_KIND_TEXT: Record<AgendaDayKind, MessageKey> = {
  teachingDay: 'today.teachingDay',
  weekend: 'today.weekend',
  examPeriod: 'today.examPeriod',
  noClasses: 'today.noClasses',
}

export function Today() {
  const { locale } = useSettings()
  const announcements = useScheduleQuery({ kind: 'announcements' }).value?.items
  const { today, agenda, error, pending, retry } = useTodayAgenda()
  const noon = new Date(`${today}T12:00:00+09:00`)
  const importantDates = (agenda?.importantDates ?? []) as ImportantDateView[]
  // A critical announcement is a full banner on top; the rest are
  // strips over the next class.
  const urgent = announcements?.filter((item) => item.severity === 'critical')
  const notices = announcements?.filter((item) => item.severity !== 'critical')
  const loading = pending && !agenda
  // A failed read with nothing cached is not an empty day: say so and offer
  // a retry instead of "nothing today".
  const failed = !agenda && !pending && error
  const exam = agenda?.exams.find((item) => item.status !== 'cancelled')
  const dayState = agenda && (agenda.calendarNotice || t(DAY_KIND_TEXT[agenda.dayKind]))

  return (
    <ScrollColumn
      className={styles.todayPage}
      head={
        <TitleRow nav className={styles.todayHeader}>
          <h1>
            {formatJst(noon, locale, { date: true })}
            <Text component="span" inherit fw={500} c="muted" ms="space4">
              {formatJst(noon, locale, { weekday: 'long' })}
            </Text>
          </h1>
          <Space flex={1} />
          <Text component="span" size="sm" c="muted" flex="none">
            {dayState}
          </Text>
        </TitleRow>
      }
    >
      <Box className={styles.todayFlow} px="space6" pt="space4" pb={36}>
        <AnnouncementBanners items={urgent} />
        {/* "No new notices" waits for the read, and never stands under a
            critical one. */}
        {notices && (notices.length > 0 || !urgent?.length) && (
          <TodayNotices items={notices} />
        )}
        <SessionReviewNotice mb="space4" />
        {importantDates.length > 0 && <ImportantDates dates={importantDates} />}
        {failed ? (
          <ErrorBanner onRetry={retry} title={failed}>
            {t('today.scheduleLoadFailed')}
          </ErrorBanner>
        ) : (
          <>
            <TodayAgenda
              rows={agenda?.rows}
              nextClass={agenda?.nextClass}
              today={today}
              loading={loading}
            />
            {exam && <NextExam exam={exam} today={today} />}
            <TodayAssignments tasks={agenda?.tasks} loading={loading} />
          </>
        )}
      </Box>
    </ScrollColumn>
  )
}

interface ImportantDatesProps {
  dates: readonly ImportantDateView[]
}

function ImportantDates({ dates }: ImportantDatesProps) {
  return (
    <Paper
      component="aside"
      withBorder
      px="space6"
      py="space5"
      className={styles.importantDates}
      aria-label={t('today.importantDates')}
    >
      <Group gap="space8">
        {dates.map((item) => (
          <Stack gap={0} key={item.id}>
            <Text size="sm" fw={600}>
              {item.label || t('today.importantDate')}
            </Text>
            {item.startDate !== item.endDate && (
              <Text size="xs" c="muted">
                {item.startDate}–{item.endDate}
              </Text>
            )}
          </Stack>
        ))}
      </Group>
    </Paper>
  )
}

interface NextExamProps {
  exam: ExamView
  today: string
}

function NextExam({ exam, today }: NextExamProps) {
  const { locale } = useSettings()
  const { openExam } = useOpenPage()
  const day =
    exam.date === today
      ? t('common.today')
      : formatJst(exam.date, locale, { date: true, weekday: 'short' })
  return (
    <NavLink
      component="button"
      type="button"
      c="muted"
      fz="sm"
      w="auto"
      mx="-space6"
      label={[t('today.nextExam'), exam.title || exam.code, day].join(' · ')}
      onClick={() => openExam(exam.key, exam.term)}
    />
  )
}
