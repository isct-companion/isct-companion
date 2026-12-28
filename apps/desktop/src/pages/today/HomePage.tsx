import type { ComponentProps } from "react";
import { ResizableWorkspace } from "../../components/ResizableWorkspace";
import { notify } from "../../components/notifications/notify";
import { Button } from "@mantine/core";
import type { CourseEntry } from "../../features/lms";
import { t, type MessageKey } from "../../i18n";
import type { WorkspaceIntent } from "../../lib/workspace-intents";
import { tokyoDate } from "../../lib/civil-date";
import { wallNow } from "../../platform/use-clock";
import { courseEditors } from "../../store/course-editors";
import { workspaceActions } from "../../store/workspace";
import { CalendarView } from "./CalendarView";
import { Today } from "./TodayPage";
import { TodayRecent } from "./TodayRecent";
import { useTodayAgenda } from "./use-today-agenda";
import styles from "./today.module.scss";
import clsx from "clsx";

type MarkSession = NonNullable<ComponentProps<typeof CalendarView>["mark"]>;

/** What the Undo toast says after a session's mark changed. */
const SESSION_MARKED: Record<Parameters<MarkSession>[1], MessageKey> = {
  exam: "app.markedExam",
  quiz: "app.markedQuiz",
  cancelled: "app.markedCancelled",
  class: "app.markedClass",
};

const markSession: MarkSession = (block, mark) =>
  void workspaceActions
    .mutate({ kind: "markSession", key: block.key, mark })
    .then(
      () =>
        notify.undoable(
          t(SESSION_MARKED[mark]),
          () =>
            void workspaceActions
              .mutate({ kind: "undoMarkSession", key: block.key })
              .catch(notify.error),
        ),
      notify.error,
    );

/** The work beside the week, with what is new under the week. */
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
  academicIntentOrThrow: (intent: WorkspaceIntent) => Promise<unknown>;
} & Pick<
  ComponentProps<typeof Today>,
  "data" | "announcements" | "openAssignments"
>) {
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
  const today = tokyoDate(new Date(wallNow()));
  const dashboard = useTodayAgenda(null, active);
  const agenda = dashboard.value?.today === today ? dashboard.value : undefined;
  const openTask = (assignmentId: string) => {
    const assignment = data.assignments.find(
      (item) => item.id === assignmentId,
    );
    if (assignment) openLecture(assignment.courseId, { assignmentId });
  };
  return (
    <div className={clsx(styles.homePage, needsSetup && styles.needsSetup)}>
      {needsSetup && (
        // One line: the welcome sheet already offered this, so after
        // "Later" the page only keeps the way back to it.
        <aside
          className={styles.homeSetup}
          aria-label={t("app.schoolAccountSetup")}
          title={t("app.connectTokyoTechForYour")}
        >
          <span>{t("app.connectYourSchoolAccounts")}</span>
          <Button variant="subtle" onClick={openAccounts}>
            {t("common.connectSchoolAccounts")} ›
          </Button>
        </aside>
      )}
      <ResizableWorkspace
        id="home"
        enabled
        firstSize="44%"
        firstMin={240}
        firstMax="50%"
        secondMin="45%"
        secondMax="100%"
      >
        <div className={styles.homeDay}>
          <Today
            data={data}
            active={active}
            announcements={announcements}
            open={(courseId, _tab, context) => openLecture(courseId, context)}
            openExam={openExam}
            openEvent={
              readOnly
                ? undefined
                : (event) =>
                    courseEditors.editEvent({ event, term: event.termId })
            }
            openTask={openTask}
            hideAssignment={hideAssignment}
            openAssignments={openAssignments}
          />
        </div>
        <div className={styles.homeWeek}>
          <CalendarView
            data={data}
            openTask={openTask}
            mark={readOnly ? undefined : markSession}
            feed={
              <TodayRecent
                items={agenda ? [...agenda.recent, ...agenda.moreRecent] : []}
                open={(courseId) => openLecture(courseId)}
                openTask={openTask}
                markSeen={
                  readOnly
                    ? undefined
                    : (list, id) =>
                        void academicIntentOrThrow({
                          kind: "markRecentSeen",
                          list,
                          id,
                        }).catch(notify.error)
                }
                markAllSeen={
                  readOnly
                    ? undefined
                    : () =>
                        void academicIntentOrThrow({
                          kind: "markAllRecentSeen",
                        }).catch(notify.error)
                }
              />
            }
            open={(block) => {
              if (block.kind === "exam" && block.termId)
                openExam(block.key, block.termId);
              else if (block.kind === "course")
                openLecture(block.id, {
                  term: block.termId,
                  date: block.date,
                  startTime: block.startTime,
                  endTime: block.endTime,
                });
              else {
                const event = data.events.find((row) => row.id === block.id);
                if (event && !readOnly)
                  courseEditors.editEvent({ event, term: event.termId });
              }
            }}
          />
        </div>
      </ResizableWorkspace>
    </div>
  );
}
