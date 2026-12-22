import { DueChip } from "../../components/DueChip";
import { EmptyState, Skeleton, UiButton } from "../../components/ui";
import { t } from "../../i18n";
import { assignmentRowStatus, submissionLabel } from "../../lib/academic";
import type { Workspace } from "../../lib/model";
import type { TaskView } from "../../platform/core-query";
import { FocusCard } from "./FocusCard";
import { openWork } from "./open-work";

/** Everything still to hand in, overdue first and then the nearest deadline. */
export function TodayAssignments({
  data,
  tasks,
  openTask,
  hideAssignment,
  openAssignments,
}: {
  data: Workspace;
  /** Absent while Core's first answer loads. */
  tasks?: TaskView;
  openTask: (assignmentId: string) => void;
  hideAssignment: (assignmentId: string) => void;
  /** Lectures' full assignment list. */
  openAssignments: () => void;
}) {
  return (
    <FocusCard
      section="assignments"
      title={t("common.assignments")}
      aside={
        <UiButton className="textButton" onClick={openAssignments}>
          {t("common.allAssignments")} ›
        </UiButton>
      }
      items={openWork(data, tasks).map(
        ({ assignment, course, deadline, state }) => {
          return {
            key: assignment.id,
            row: (
              <>
                <UiButton
                  className="focusRow"
                  onClick={() => openTask(assignment.id)}
                >
                  <b>{assignment.title}</b>
                  <span className="focusMeta">
                    {deadline && (
                      <DueChip
                        due={deadline}
                        submitted={
                          assignmentRowStatus(state, deadline).submitted
                        }
                        locale={data.settings.locale}
                      />
                    )}
                    <small>
                      {course?.title ?? "LMS"} ·{" "}
                      {submissionLabel(assignment, t, state)}
                    </small>
                  </span>
                </UiButton>
                <UiButton
                  className="textButton focusHide"
                  onClick={() => hideAssignment(assignment.id)}
                >
                  {t("common.hide")}
                </UiButton>
              </>
            ),
          };
        },
      )}
    >
      {tasks ? (
        <EmptyState compact>{t("today.nothingDueThisWeek")}</EmptyState>
      ) : (
        <Skeleton count={2} />
      )}
    </FocusCard>
  );
}
