import type { ComponentProps } from "react";
import { TitleRow } from "../../components/TitleRow";
import type { AgendaDayKind } from "../../generated/persistence";
import { ResizableWorkspace } from "../../components/ResizableWorkspace";
import { notify } from "../../components/notifications/notify";
import { UiButton } from "../../components/ui";
import type { CourseEntry } from "../../features/lms";
import { t } from "../../i18n";
import { formatJst, tokyoDate } from "../../lib/civil-date";
import type { Workspace } from "../../lib/model";
import type { WorkspaceIntent } from "../../lib/workspace-intents";
import { useClock } from "../../platform/use-clock";
import { useDayChoice } from "./days";
import { DayTimeline } from "./DayTimeline";
import { DayWork } from "./DayWork";
import { useSessions } from "./sessions";
import { TodayExams } from "./TodayExams";
import { Today } from "./TodayPage";
import { useTodayAgenda } from "./use-today-agenda";
import "./today.css";

const teachingLabel = {
  teachingDay: "today.teachingDay",
  weekend: "today.weekend",
  examPeriod: "today.examPeriod",
  noClasses: "today.noClasses",
} as const satisfies Record<AgendaDayKind, Parameters<typeof t>[0]>;

/** Today: the overview beside the chosen day, its sessions over the work to
 * hand in. */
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
  const now = useClock(active);
  const today = tokyoDate(new Date(now));
  const { date, slide, choose } = useDayChoice(today);
  const dashboard = useTodayAgenda(today, active);
  const { agenda } = dashboard;
  const { locale } = data.settings;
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
  const hide = readOnly ? undefined : hideAssignment;
  const openTask = (assignmentId: string) => {
    const assignment = data.assignments.find(
      (item) => item.id === assignmentId,
    );
    if (assignment) openLecture(assignment.courseId, { assignmentId });
  };
  return (
    <div className="homePage">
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
      <ResizableWorkspace
        id="today"
        enabled
        firstMin="45%"
        secondSize={360}
        secondMin={280}
        secondMax="50%"
        secondCollapsible
      >
        <Today
          data={data}
          now={now}
          today={today}
          date={date}
          choose={choose}
          dashboard={dashboard}
          active={active}
          announcements={announcements}
          sessions={sessions}
          open={openLecture}
          openTask={openTask}
          hideAssignment={hide}
          openAssignments={openAssignments}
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
        <div className="daySide">
          <DayTimeline
            today={today}
            date={date}
            slide={slide}
            todayRows={agenda?.rows}
            active={active}
            locale={locale}
            sessions={sessions}
          />
          {agenda && (
            <DayWork
              data={data}
              tasks={agenda.tasks}
              date={date}
              openTask={openTask}
              hideAssignment={hide}
            >
              <TodayExams
                exams={agenda.exams}
                today={today}
                locale={locale}
                openExam={openExam}
              />
            </DayWork>
          )}
        </div>
      </ResizableWorkspace>
      {editor}
    </div>
  );
}
