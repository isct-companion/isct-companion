import { TitleRow } from "../../components/TitleRow";
import { useEffect, useRef } from "react";
import { t } from "../../i18n";
import { UnstyledButton, Paper } from "@mantine/core";
import { ErrorBanner, useReveal } from "../../components/ui";
import { type PersonalEvent, type Workspace } from "../../lib/model";
import { formatJst, tokyoDate } from "../../lib/civil-date";
import { wallNow } from "../../platform/use-clock";
import { AnnouncementBanners } from "../../components/notifications/AnnouncementBanners";
import type {
  AgendaDayKind,
  AnnouncementView,
} from "../../generated/persistence";
import type { ImportantDateView } from "../../platform/core-query";
import { useTodayAgenda } from "./use-today-agenda";
import { TodayAgenda } from "./TodayAgenda";
import { TodayAssignments } from "./TodayAssignments";
import { TodayNotices } from "./TodayNotices";
import styles from "./today.module.scss";
import clsx from "clsx";
import shell from "../../app/shell.module.scss";
import titleRow from "../../components/title-row.module.scss";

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
  focusSection,
  selection,
  active = true,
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
  active?: boolean;
  selection?: { courseId: string; assignmentId?: string };
  focusSection?: { section: "classes" | "assignments"; request: number };
}) {
  const page = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (focusSection)
      page.current
        ?.querySelector(`[data-today-section="${focusSection.section}"]`)
        ?.scrollIntoView?.({ block: "start" });
  }, [focusSection]);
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
    <div className={clsx(shell.page, styles.todayPage)} ref={page}>
      <TitleRow nav className={styles.todayHeader}>
        <h1>
          {formatJst(viewDate, data.settings.locale, {
            date: true,
          })}
          <span className={styles.todayEyebrow}>
            {formatJst(viewDate, data.settings.locale, {
              weekday: "long",
            })}
          </span>
        </h1>
        <span className={titleRow.titleRowSpacer} />
        <span className={styles.teachingState}>{stateLabel}</span>
      </TitleRow>

      <div className={styles.todayFlow}>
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
            className={styles.importantDates}
            aria-label={t("today.importantDates")}
          >
            {importantDates.map((item) => (
              <span key={item.id}>
                <b>{item.label || t("today.importantDate")}</b>
                {item.startDate !== item.endDate && (
                  <small>
                    {item.startDate}–{item.endDate}
                  </small>
                )}
              </span>
            ))}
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
              selection={selection}
              open={open}
              openExam={openExam}
              openEvent={openEvent}
            />
            {exam && (
              <UnstyledButton
                className={styles.nextExam}
                onClick={() => openExam?.(exam.key, exam.term)}
              >
                {t("today.nextExam")} · {exam.title || exam.code} ·{" "}
                {exam.date === todayIso
                  ? t("common.today")
                  : formatJst(exam.date, data.settings.locale, {
                      date: true,
                      weekday: "short",
                    })}
              </UnstyledButton>
            )}
            <TodayAssignments
              data={data}
              taskView={tasks}
              tasksLoading={tasksLoading}
              tasksReveal={tasksReveal}
              selection={selection}
              openTask={openTask}
              hideAssignment={hideAssignment}
              openAssignments={openAssignments}
            />
          </>
        )}
      </div>
    </div>
  );
}
