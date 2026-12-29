import { useCallback, useState, type ComponentProps } from "react";
import { usePanelRef } from "react-resizable-panels";
import {
  ResizableWorkspace,
  WorkspaceSidebarToggle,
} from "../../components/ResizableWorkspace";
import { TitlebarNav } from "../../components/TitleRow";
import { notify } from "../../components/notifications/notify";
import { UiButton } from "../../components/ui";
import type { CourseEntry } from "../../features/lms";
import { t, type MessageKey } from "../../i18n";
import type { SessionReview } from "../../generated/persistence";
import type { WorkspaceIntent } from "../../lib/workspace-intents";
import { useScheduleQuery } from "../../platform/core-query";
import { courseEditors } from "../../store/course-editors";
import { workspaceActions } from "../../store/workspace";
import { CalendarView } from "./CalendarView";
import { SessionReviewDialog, SessionReviewNotice } from "./SessionReviews";
import { Today } from "./TodayPage";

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

/** Today beside the week. */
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
  // Today folds away beside the calendar as the lecture list does.
  const todayPanel = usePanelRef();
  const [todayFolded, setTodayFolded] = useState(false);
  const waiting = useScheduleQuery<SessionReview[]>(
    { kind: "sessionReviews" },
    active && !readOnly,
  );
  // The review being decided: one a block opened by its id, or the list.
  const [reviewing, setReviewing] = useState<{ id?: string }>();
  const closeReviews = useCallback(() => setReviewing(undefined), []);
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
  const todayToggle = (
    <WorkspaceSidebarToggle
      panel={todayPanel}
      collapsed={todayFolded}
      controls="home-today"
    />
  );
  return (
    <div
      className={`homePage${needsSetup ? " needsSetup" : ""}`}
      data-sidebar-collapsed={todayFolded}
    >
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
        id="home"
        enabled
        firstSize={360}
        firstCollapsible
        firstPanelRef={todayPanel}
        onFirstCollapse={setTodayFolded}
        firstMin={240}
        firstMax="50%"
        secondMin="45%"
      >
        <div className="homeDay" id="home-today" inert={todayFolded}>
          <Today
            data={data}
            sidebar={todayFolded ? undefined : todayToggle}
            active={active && !todayFolded}
            announcements={announcements}
            notice={
              waiting.value?.length ? (
                <SessionReviewNotice
                  count={waiting.value.length}
                  open={() => setReviewing({})}
                />
              ) : undefined
            }
            openExam={openExam}
            open={(courseId, _tab, context) => openLecture(courseId, context)}
            openEvent={
              readOnly
                ? undefined
                : (event) =>
                    courseEditors.editEvent({ event, term: event.termId })
            }
            openTask={(assignmentId) => {
              const assignment = data.assignments.find(
                (item) => item.id === assignmentId,
              );
              if (assignment)
                openLecture(assignment.courseId, { assignmentId });
            }}
            hideAssignment={hideAssignment}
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
            openAssignments={openAssignments}
          />
        </div>
        <div className="homeWeek">
          <CalendarView
            data={data}
            titleStart={
              todayFolded ? <TitlebarNav sidebar={todayToggle} /> : undefined
            }
            mark={readOnly ? undefined : markSession}
            review={(id) => setReviewing({ id })}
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
      {reviewing && waiting.value && (
        <SessionReviewDialog
          reviews={waiting.value}
          opened={reviewing.id}
          locale={data.settings.locale}
          pending={waiting.pending}
          close={closeReviews}
        />
      )}
    </div>
  );
}
