import { useState } from "react";
import { TitleRow } from "../../components/TitleRow";
import { ExamCards } from "../../components/exams/ExamCards";
import { AnnouncementBanners } from "../../components/notifications/AnnouncementBanners";
import { MoreToggle } from "../../components/ui";
import type {
  AgendaDayKind,
  AnnouncementView,
  RecentKind,
} from "../../generated/persistence";
import { t } from "../../i18n";
import { formatJst } from "../../lib/civil-date";
import { ScheduleRead } from "./days";
import { NextUp } from "./NextUp";
import type { Sessions } from "./sessions";
import { TodayRecent } from "./TodayRecent";
import type { useTodayAgenda } from "./use-today-agenda";
import { WeekOverview } from "./WeekOverview";

const teachingLabel = {
  teachingDay: "today.teachingDay",
  weekend: "today.weekend",
  examPeriod: "today.examPeriod",
  noClasses: "today.noClasses",
} as const satisfies Record<AgendaDayKind, Parameters<typeof t>[0]>;

/** Today shows the first three exams and folds the rest, on every platform
 * (iOS and Android TodayScreen). */
const FOLDED_EXAMS = 3;

/** Today at a glance: what is next, what is new, the week and its exams. */
export function Today({
  today,
  dashboard,
  locale,
  active,
  announcements,
  sessions,
  open,
  openExam,
  openTask,
  markRecentSeen,
  markAllRecentSeen,
}: {
  today: string;
  dashboard: ReturnType<typeof useTodayAgenda>;
  locale: string;
  active: boolean;
  announcements?: readonly AnnouncementView[];
  sessions: Sessions;
  open: (courseId: string) => void;
  openExam: (key: string, term: string) => void;
  openTask: (assignmentId: string) => void;
  /** Absent when the workspace is read-only. */
  markRecentSeen?: (list: RecentKind, id: string) => void;
  markAllRecentSeen?: () => void;
}) {
  const [examsExpanded, setExamsExpanded] = useState(false);
  const { agenda } = dashboard;
  const importantDates = agenda?.importantDates ?? [];
  const exams = agenda?.exams ?? [];
  return (
    <div className="page todayPage">
      <TitleRow nav className="todayHeader">
        <h1>
          {formatJst(today, locale, { date: true })}
          <span className="todayEyebrow">
            {formatJst(today, locale, { weekday: "long" })}
          </span>
        </h1>
        <span className="titleRowSpacer" />
        <span className="teachingState">
          {agenda &&
            (agenda.calendarNotice || t(teachingLabel[agenda.dayKind]))}
        </span>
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
        <ScheduleRead read={dashboard} rows={2}>
          {agenda && (
            <>
              <NextUp agenda={agenda} locale={locale} sessions={sessions} />
              <TodayRecent
                items={[...agenda.recent, ...agenda.moreRecent]}
                open={open}
                openTask={openTask}
                markSeen={markRecentSeen}
                markAllSeen={markAllRecentSeen}
              />
            </>
          )}
        </ScheduleRead>
        <WeekOverview today={today} active={active} sessions={sessions} />
        {exams.length > 0 && (
          <section
            className="todaySection"
            aria-label={t("today.upcomingExams")}
          >
            <header>
              <h2>{t("today.upcomingExams")}</h2>
            </header>
            <ExamCards
              exams={examsExpanded ? exams : exams.slice(0, FOLDED_EXAMS)}
              open={open}
              openExam={openExam}
            />
            {exams.length > FOLDED_EXAMS && (
              <MoreToggle
                open={examsExpanded}
                count={exams.length - FOLDED_EXAMS}
                onToggle={() => setExamsExpanded((value) => !value)}
              />
            )}
          </section>
        )}
      </div>
    </div>
  );
}
