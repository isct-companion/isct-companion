import { AnnouncementBanners } from "../../components/notifications/AnnouncementBanners";
import type { AnnouncementView, RecentKind } from "../../generated/persistence";
import { t } from "../../i18n";
import type { Workspace } from "../../lib/model";
import { ScheduleRead } from "./days";
import { DeadlineCard } from "./DeadlineCard";
import { DayStrip } from "./DayStrip";
import { NextClass } from "./NextClass";
import type { Sessions } from "./sessions";
import { TodayRecent } from "./TodayRecent";
import type { useTodayAgenda } from "./use-today-agenda";

/** Today at a glance: the next class beside the days work is due on, the
 * classes of the days around them, and what is new. */
export function Today({
  data,
  now,
  today,
  date,
  choose,
  dashboard,
  active,
  announcements,
  sessions,
  open,
  openTask,
  openAssignments,
  markRecentSeen,
  markAllRecentSeen,
}: {
  data: Workspace;
  now: string;
  today: string;
  /** The day chosen in the strip. */
  date: string;
  choose: (date: string) => void;
  dashboard: ReturnType<typeof useTodayAgenda>;
  active: boolean;
  announcements?: readonly AnnouncementView[];
  sessions: Sessions;
  open: (courseId: string) => void;
  openTask: (assignmentId: string) => void;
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
              <DeadlineCard
                data={data}
                tasks={agenda.tasks}
                today={today}
                date={date}
                choose={choose}
                openAssignments={openAssignments}
              />
            </div>
          )}
        </ScheduleRead>
        <DayStrip
          today={today}
          date={date}
          choose={choose}
          active={active}
          locale={locale}
          sessions={sessions}
        />
        {agenda && (
          <TodayRecent
            items={[...agenda.recent, ...agenda.moreRecent]}
            now={now}
            locale={locale}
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
