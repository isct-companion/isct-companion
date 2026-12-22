import { TitleRow } from "../../components/TitleRow";
import { AnnouncementBanners } from "../../components/notifications/AnnouncementBanners";
import type {
  AgendaDayKind,
  AnnouncementView,
  RecentKind,
} from "../../generated/persistence";
import { t } from "../../i18n";
import { formatJst } from "../../lib/civil-date";
import type { Workspace } from "../../lib/model";
import { ScheduleRead } from "./days";
import { DayStrip } from "./DayStrip";
import { NextClass } from "./NextClass";
import type { HideAssignment } from "./open-work";
import type { Sessions } from "./sessions";
import { TodayRecent } from "./TodayRecent";
import { WorkCard } from "./WorkCard";
import type { useTodayAgenda } from "./use-today-agenda";

const teachingLabel = {
  teachingDay: "today.teachingDay",
  weekend: "today.weekend",
  examPeriod: "today.examPeriod",
  noClasses: "today.noClasses",
} as const satisfies Record<AgendaDayKind, Parameters<typeof t>[0]>;

/** Today at a glance: the next class beside the work to hand in, the days
 * around them, and what is new. */
export function Today({
  data,
  now,
  today,
  dashboard,
  active,
  announcements,
  sessions,
  open,
  openTask,
  hideAssignment,
  openAssignments,
  markRecentSeen,
  markAllRecentSeen,
}: {
  data: Workspace;
  now: string;
  today: string;
  dashboard: ReturnType<typeof useTodayAgenda>;
  active: boolean;
  announcements?: readonly AnnouncementView[];
  sessions: Sessions;
  open: (courseId: string) => void;
  openTask: (assignmentId: string) => void;
  hideAssignment: HideAssignment;
  openAssignments: () => void;
  /** Absent when the workspace is read-only. */
  markRecentSeen?: (list: RecentKind, id: string) => void;
  markAllRecentSeen?: () => void;
}) {
  const { agenda } = dashboard;
  const { locale } = data.settings;
  const importantDates = agenda?.importantDates ?? [];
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
        <ScheduleRead read={dashboard} rows={1}>
          {agenda && (
            <div className="leadCards">
              <NextClass
                agenda={agenda}
                now={now}
                locale={locale}
                sessions={sessions}
              />
              <WorkCard
                data={data}
                tasks={agenda.tasks}
                openTask={openTask}
                hideAssignment={hideAssignment}
                openAssignments={openAssignments}
              />
            </div>
          )}
        </ScheduleRead>
        <DayStrip
          data={data}
          tasks={agenda?.tasks}
          today={today}
          active={active}
          locale={locale}
          sessions={sessions}
          openTask={openTask}
          hideAssignment={hideAssignment}
        />
        {agenda && (
          <TodayRecent
            items={[...agenda.recent, ...agenda.moreRecent]}
            open={open}
            openTask={openTask}
            markSeen={markRecentSeen}
            markAllSeen={markAllRecentSeen}
          />
        )}
      </div>
    </div>
  );
}
