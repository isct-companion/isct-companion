import { ScrollColumn } from "../../components/ScrollColumn";
import { TitleRow } from "../../components/TitleRow";
import { t } from "../../i18n";
import { Box, Group, NavLink, Paper, Space, Stack, Text } from "@mantine/core";
import { ErrorBanner, useReveal } from "../../components/ui";
import { type PersonalEvent, type Workspace } from "../../lib/model";
import { formatJst, tokyoDate } from "../../lib/civil-date";
import { wallNow } from "../../lib/clock";
import { AnnouncementBanners } from "../../features/announcements/AnnouncementBanners";
import type {
  AgendaDayKind,
  AnnouncementView,
} from "../../generated/persistence";
import type { ImportantDateView } from "../../api/core-query";
import { useTodayAgenda } from "./use-today-agenda";
import { TodayAgenda } from "./TodayAgenda";
import { TodayAssignments } from "./TodayAssignments";
import { TodayNotices } from "./TodayNotices";
import styles from "./today.module.scss";

const teachingLabel = {
  teachingDay: "today.teachingDay",
  weekend: "today.weekend",
  examPeriod: "today.examPeriod",
  noClasses: "today.noClasses",
} as const satisfies Record<AgendaDayKind, Parameters<typeof t>[0]>;

export function Today({
  data,
  announcements,
  open,
  openExam,
  openEvent,
  openTask,
  openAssignments,
  hideAssignment,
  active,
}: {
  data: Workspace;
  announcements?: readonly AnnouncementView[];
  open: Parameters<typeof TodayAgenda>[0]["open"];
  openExam?: (key: string, term: string) => void;
  /** Absent when the workspace is read-only. */
  openEvent?: (event: PersonalEvent) => void;
  openTask: (assignmentId: string) => void;
  /** Lecture Desk's full assignment archive. */
  openAssignments?: () => void;
  hideAssignment: (assignmentId: string) => void;
  active: boolean;
}) {
  const dashboard = useTodayAgenda(null, active);
  const todayIso = tokyoDate(new Date(wallNow()));
  const agenda =
    dashboard.value?.today === todayIso ? dashboard.value : undefined;
  const viewDate = new Date(`${todayIso}T12:00:00+09:00`);
  const importantDates = (agenda?.importantDates ?? []) as ImportantDateView[];
  // A critical announcement is a full banner on top; the rest are
  // strips over the next class.
  const urgentNotices = announcements?.filter(
    (item) => item.severity === "critical",
  );
  const notices = announcements?.filter((item) => item.severity !== "critical");
  // A failed read with nothing cached is not an empty day: say so and offer
  // a retry instead of "nothing today".
  const failed = !agenda && !dashboard.pending && dashboard.error;
  const tasks = agenda?.tasks;
  const tasksLoading = dashboard.pending && !tasks;
  const tasksReveal = useReveal(tasksLoading);
  const exam = agenda?.exams.find((item) => item.status !== "cancelled");
  const stateLabel =
    agenda?.calendarNotice || (agenda ? t(teachingLabel[agenda.dayKind]) : "");

  return (
    <ScrollColumn
      className={styles.todayPage}
      head={
        <TitleRow nav className={styles.todayHeader}>
          <h1>
            {formatJst(viewDate, data.settings.locale, {
              date: true,
            })}
            <Text component="span" inherit fw={500} c="muted" ms="space4">
              {formatJst(viewDate, data.settings.locale, {
                weekday: "long",
              })}
            </Text>
          </h1>
          <Space flex={1} />
          <Text component="span" size="sm" c="muted" flex="none">
            {stateLabel}
          </Text>
        </TitleRow>
      }
    >
      <Box className={styles.todayFlow} px="space6" pt="space4" pb={36}>
        <AnnouncementBanners items={urgentNotices} />
        {/* "No new notices" waits for the read, and never stands under a
            critical one. */}
        {notices && (notices.length > 0 || !urgentNotices?.length) && (
          <TodayNotices items={notices} />
        )}
        {importantDates.length > 0 && (
          <Paper
            component="aside"
            withBorder
            px="space6"
            py="space5"
            className={styles.importantDates}
            aria-label={t("today.importantDates")}
          >
            <Group gap="space8">
              {importantDates.map((item) => (
                <Stack gap={0} key={item.id}>
                  <Text size="sm" fw={600}>
                    {item.label || t("today.importantDate")}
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
        )}
        {failed ? (
          <ErrorBanner onRetry={dashboard.retry} title={failed}>
            {t("today.scheduleLoadFailed")}
          </ErrorBanner>
        ) : (
          <>
            <TodayAgenda
              data={data}
              rows={agenda?.rows}
              nextClass={agenda?.nextClass}
              todayIso={todayIso}
              scheduleLoading={dashboard.pending && !agenda}
              open={open}
              openExam={openExam}
              openEvent={openEvent}
            />
            {exam && (
              <NavLink
                component="button"
                type="button"
                c="muted"
                fz="sm"
                w="auto"
                mx="-space6"
                label={[
                  t("today.nextExam"),
                  exam.title || exam.code,
                  exam.date === todayIso
                    ? t("common.today")
                    : formatJst(exam.date, data.settings.locale, {
                        date: true,
                        weekday: "short",
                      }),
                ].join(" · ")}
                onClick={() => openExam?.(exam.key, exam.term)}
              />
            )}
            <TodayAssignments
              data={data}
              taskView={tasks}
              tasksLoading={tasksLoading}
              tasksReveal={tasksReveal}
              openTask={openTask}
              hideAssignment={hideAssignment}
              openAssignments={openAssignments}
            />
          </>
        )}
      </Box>
    </ScrollColumn>
  );
}
