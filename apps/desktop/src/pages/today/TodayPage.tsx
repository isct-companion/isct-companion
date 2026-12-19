import { TitleRow } from "../../components/TitleRow";
import { ExamCards } from "../../components/exams/ExamCards";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { t } from "../../i18n";
import { ErrorBanner, UiButton, useReveal } from "../../components/ui";
import { type PersonalEvent, type Workspace } from "../../lib/model";
import { formatJst, tokyoDate } from "../../lib/civil-date";
import { wallNow } from "../../platform/use-clock";
import { AnnouncementBanners } from "../../components/notifications/AnnouncementBanners";
import type {
  AgendaDayKind,
  AnnouncementView,
  RecentKind,
} from "../../generated/persistence";
import type { ImportantDateView } from "../../platform/core-query";
import { useTodayAgenda } from "./use-today-agenda";
import { TodayAssignments } from "./TodayAssignments";
import { TodayAgenda } from "./TodayAgenda";
import { TodayRecent } from "./TodayRecent";

const teachingLabel = {
  teachingDay: "today.teachingDay",
  weekend: "today.weekend",
  examPeriod: "today.examPeriod",
  noClasses: "today.noClasses",
} as const satisfies Record<AgendaDayKind, Parameters<typeof t>[0]>;

/** Today shows the first three exams and folds the rest, on every platform
 * (iOS and Android TodayScreen). */
const FOLDED_EXAMS = 3;

export function Today({
  data,
  announcements,
  open,
  openExam,
  openEvent,
  openTask,
  openAssignments,
  hideAssignment,
  markRecentSeen,
  markAllRecentSeen,
  focusSection,
  selection,
  sidebar,
  active = true,
}: {
  data: Workspace;
  announcements?: readonly AnnouncementView[];
  open: (
    courseId: string,
    tab?: "assignments",
    context?: { date: string; startTime: string; endTime: string },
  ) => void;
  openExam?: (key: string, term: string) => void;
  /** Absent when the workspace is read-only. */
  openEvent?: (event: PersonalEvent) => void;
  openTask: (assignmentId: string) => void;
  /** Lecture Desk's full assignment archive. */
  openAssignments?: () => void;
  hideAssignment: (assignmentId: string) => void;
  /** Absent when the workspace is read-only. */
  markRecentSeen?: (list: RecentKind, id: string) => void;
  markAllRecentSeen?: () => void;
  active?: boolean;
  selection?: { courseId: string; assignmentId?: string };
  focusSection?: { section: "classes" | "assignments"; request: number };
  /** The button that folds Today away beside the calendar. */
  sidebar?: ReactNode;
}) {
  const page = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (focusSection)
      page.current
        ?.querySelector(`[data-today-section="${focusSection.section}"]`)
        ?.scrollIntoView?.({ block: "start" });
  }, [focusSection]);
  const dashboard = useTodayAgenda(null, active);
  const [examsExpanded, setExamsExpanded] = useState(false);
  const todayIso = tokyoDate(new Date(wallNow()));
  const agenda =
    dashboard.value?.today === todayIso ? dashboard.value : undefined;
  const viewDate = new Date(`${todayIso}T12:00:00+09:00`);
  const importantDates = (agenda?.importantDates ?? []) as ImportantDateView[];
  const scheduleLoading = dashboard.pending && !agenda;
  // A failed read with nothing cached is not an empty day: say so and offer
  // a retry instead of "nothing today".
  const failed = !agenda && !dashboard.pending && dashboard.error;
  const reveal = useReveal(scheduleLoading);
  const tasks = agenda?.tasks;
  const tasksLoading = dashboard.pending && !tasks;
  const tasksReveal = useReveal(tasksLoading);
  const stateLabel =
    agenda?.calendarNotice || (agenda ? t(teachingLabel[agenda.dayKind]) : "");

  return (
    <div className="page todayPage" ref={page}>
      <TitleRow nav sidebar={sidebar} className="todayHeader">
        <h1>
          {formatJst(viewDate, data.settings.locale, {
            date: true,
          })}
          <span className="todayEyebrow">
            {formatJst(viewDate, data.settings.locale, {
              weekday: "long",
            })}
          </span>
        </h1>
        <span className="titleRowSpacer" />
        <span className="teachingState">{stateLabel}</span>
      </TitleRow>

      <div className="todayFlow">
        <AnnouncementBanners items={announcements} />
        {importantDates.length > 0 && (
          <aside
            className="importantDates"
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
          </aside>
        )}
        {agenda && agenda.exams.length > 0 && (
          <section
            className="todaySection"
            aria-label={t("today.upcomingExams")}
          >
            <header>
              <h2>{t("today.upcomingExams")}</h2>
            </header>
            <ExamCards
              exams={
                examsExpanded
                  ? agenda.exams
                  : agenda.exams.slice(0, FOLDED_EXAMS)
              }
              open={(id) => open(id)}
              openExam={openExam}
            />
            {agenda.exams.length > FOLDED_EXAMS && (
              <UiButton
                className="textButton moreToggle"
                onClick={() => setExamsExpanded((value) => !value)}
              >
                {examsExpanded
                  ? t("common.showLess")
                  : t("common.countMore", {
                      count: agenda.exams.length - FOLDED_EXAMS,
                    })}
              </UiButton>
            )}
          </section>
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
              scheduleLoading={scheduleLoading}
              scheduleReveal={reveal}
              selection={selection}
              open={open}
              openExam={openExam}
              openEvent={openEvent}
            />
            {agenda && (
              <TodayRecent
                first={agenda.recent}
                more={agenda.moreRecent}
                open={(courseId) => open(courseId)}
                openTask={openTask}
                markSeen={markRecentSeen}
                markAllSeen={markAllRecentSeen}
              />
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
