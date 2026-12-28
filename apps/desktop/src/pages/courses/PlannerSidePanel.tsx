import type {
  CourseConflict,
  PlanMove,
  YearPlan,
} from "../../generated/persistence";
import type { Course, TermId } from "../../lib/model";
import type { WorkspaceOverview } from "../../platform/core-query";
import { courseEditors } from "../../store/course-editors";
import { ClashPanel } from "./ClashPanel";
import { CoursePanel } from "./CoursePanel";
import type { DraftActions } from "./useDraftActions";
import type { PlanActions } from "./usePlan";

/** The right-hand panel of the planner: the selected course over the year's
 * clash list, so closing a course opened from the clash list returns to it. */
export function PlannerSidePanel({
  panelCourse,
  panelPlacement,
  clashesOpen,
  courseTerm,
  readOnly,
  trials,
  panelMove,
  conflicts,
  plan,
  draftActions,
  closePanel,
  clearCourse,
  openCourse,
  closeClashes,
  openWeb,
  openPastExams,
  openLecture,
  findOtherTimes,
}: {
  panelCourse?: Course;
  panelPlacement?: WorkspaceOverview["placements"][string];
  clashesOpen: boolean;
  courseTerm: TermId;
  readOnly: boolean;
  trials?: YearPlan["trials"];
  panelMove?: PlanMove;
  conflicts: CourseConflict[];
  plan: PlanActions;
  draftActions: DraftActions;
  closePanel: (courseId: string) => () => void;
  clearCourse: () => void;
  openCourse: (courseId: string) => void;
  closeClashes: () => void;
  openWeb: (url: string) => void;
  openPastExams?: (courseId: string) => void;
  openLecture: (courseId: string) => void;
  findOtherTimes: (course: Course) => void;
}) {
  if (panelCourse) {
    const panelDraft = draftActions.isDraft(panelCourse.id);
    return (
      <CoursePanel
        key={panelCourse.id}
        course={panelCourse}
        readOnly={readOnly}
        close={clearCourse}
        timetable={panelPlacement?.timetable}
        term={courseTerm}
        trial={trials?.[panelCourse.id]}
        adoptTrial={
          panelDraft
            ? (offering) => {
                const trial = trials?.[panelCourse.id];
                const done = closePanel(panelCourse.id);
                // Only a matching class is adopted as it is; one at a
                // new time is the person's own class change.
                if (trial?.check.kind === "matches")
                  plan.adopt(
                    [
                      {
                        courseId: panelCourse.id,
                        offeringId: offering.id,
                      },
                    ],
                    done,
                  );
                else
                  plan.changeClass(
                    panelCourse.id,
                    panelCourse.title,
                    offering,
                    trial?.termId,
                    done,
                  );
              }
            : undefined
        }
        draft={
          panelDraft && panelPlacement?.planState
            ? {
                move: panelMove,
                state: panelPlacement.planState,
                busy: plan.busy,
                changeClass: (course) =>
                  panelMove &&
                  plan.changeClass(
                    panelCourse.id,
                    panelCourse.title,
                    course,
                    panelMove.draftTerm,
                  ),
                moveTo: (to) =>
                  panelMove &&
                  plan.moveTo(
                    panelCourse.id,
                    panelCourse.title,
                    panelMove,
                    to,
                    closePanel(panelCourse.id),
                  ),
                canChoose: draftActions.canChoose,
                mark: (state) =>
                  void draftActions.markDraft(
                    panelCourse.id,
                    panelCourse.title,
                    state,
                  ),
                remove: () =>
                  plan.remove(
                    panelCourse.id,
                    courseTerm,
                    closePanel(panelCourse.id),
                  ),
              }
            : undefined
        }
        showOnTimetable={(on) =>
          void draftActions.showOnTimetable(panelCourse, on)
        }
        edit={() =>
          courseEditors.editCourse({
            course: panelCourse,
            term: courseTerm,
          })
        }
        editIntensive={() => courseEditors.editIntensive(panelCourse.id)}
        openWeb={(url) => openWeb(url)}
        openPastExams={openPastExams && (() => openPastExams(panelCourse.id))}
        openLecture={() => openLecture(panelCourse.id)}
        conflicts={conflicts}
        conflictRemoval={draftActions.planRemoval}
        openCourse={openCourse}
        findOtherTimes={() => findOtherTimes(panelCourse)}
      />
    );
  }
  if (!clashesOpen) return null;
  return (
    <ClashPanel
      term={courseTerm}
      readOnly={readOnly}
      plan={plan}
      close={closeClashes}
      openCourse={openCourse}
    />
  );
}
