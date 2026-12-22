import type { ComponentProps } from "react";
import { ResizableWorkspace } from "../../components/ResizableWorkspace";
import { notify } from "../../components/notifications/notify";
import { UiButton } from "../../components/ui";
import type { CourseEntry } from "../../features/lms";
import { t } from "../../i18n";
import { tokyoDate } from "../../lib/civil-date";
import type { Workspace } from "../../lib/model";
import type { WorkspaceIntent } from "../../lib/workspace-intents";
import { useClock } from "../../platform/use-clock";
import { DayTimeline } from "./DayTimeline";
import { useSessions } from "./sessions";
import { TodayAssignments } from "./TodayAssignments";
import { Today } from "./TodayPage";
import { useTodayAgenda } from "./use-today-agenda";
import "./today.css";

/** Today: the overview beside one day's timeline and the nearest deadlines. */
export function HomePage({
  data,
  active,
  readOnly,
  needsSetup,
  announcements,
  openAccounts,
  openLecture,
  openExam,
  openAssignments,
  academicIntentOrThrow,
}: {
  data: Workspace;
  active: boolean;
  readOnly: boolean;
  /** No school account and no course yet. */
  needsSetup: boolean;
  openAccounts: () => void;
  openLecture: (
    courseId: string,
    context?: Omit<CourseEntry, "courseId" | "request">,
  ) => void;
  openExam: (key: string, term: string) => void;
  openAssignments: () => void;
  academicIntentOrThrow: (intent: WorkspaceIntent) => Promise<unknown>;
} & Pick<ComponentProps<typeof Today>, "announcements">) {
  const today = tokyoDate(new Date(useClock(active)));
  const dashboard = useTodayAgenda(today, active);
  const { sessions, editor } = useSessions({
    events: data.events,
    readOnly,
    openLecture,
    openExam,
  });
  const setHidden = (assignmentId: string, hidden: boolean) =>
    academicIntentOrThrow({ kind: "setAssignmentMark", assignmentId, hidden });
  const hideAssignment = (assignmentId: string) =>
    void setHidden(assignmentId, true).then(
      () =>
        notify.undoable(
          t("today.assignmentHidden"),
          () => void setHidden(assignmentId, false).catch(notify.error),
        ),
      notify.error,
    );
  const openTask = (assignmentId: string) => {
    const assignment = data.assignments.find(
      (item) => item.id === assignmentId,
    );
    if (assignment) openLecture(assignment.courseId, { assignmentId });
  };
  return (
    <div className={`homePage${needsSetup ? " needsSetup" : ""}`}>
      {needsSetup && (
        // One line: the welcome sheet already offered this, so after
        // "Later" the page only keeps the way back to it.
        <aside
          className="homeSetup"
          aria-label={t("app.schoolAccountSetup")}
          title={t("app.connectTokyoTechForYour")}
        >
          <span>{t("app.connectYourSchoolAccounts")}</span>
          <UiButton className="textButton" onClick={openAccounts}>
            {t("common.connectSchoolAccounts")} ›
          </UiButton>
        </aside>
      )}
      <ResizableWorkspace
        id="today"
        enabled
        firstMin="45%"
        secondSize={360}
        secondMin={280}
        secondMax="50%"
      >
        <Today
          today={today}
          dashboard={dashboard}
          locale={data.settings.locale}
          active={active}
          announcements={announcements}
          sessions={sessions}
          open={openLecture}
          openExam={openExam}
          openTask={openTask}
          markRecentSeen={
            readOnly
              ? undefined
              : (list, id) =>
                  void academicIntentOrThrow({
                    kind: "markRecentSeen",
                    list,
                    id,
                  }).catch(notify.error)
          }
          markAllRecentSeen={
            readOnly
              ? undefined
              : () =>
                  void academicIntentOrThrow({
                    kind: "markAllRecentSeen",
                  }).catch(notify.error)
          }
        />
        <div className="homeSide">
          <DayTimeline
            today={today}
            todayRows={dashboard.agenda?.rows}
            active={active}
            locale={data.settings.locale}
            sessions={sessions}
          />
          {/* A failed read is said once, in the overview. */}
          {!dashboard.failed && (
            <TodayAssignments
              data={data}
              tasks={dashboard.agenda?.tasks}
              openTask={openTask}
              hideAssignment={hideAssignment}
              openAssignments={openAssignments}
            />
          )}
        </div>
      </ResizableWorkspace>
      {editor}
    </div>
  );
}
