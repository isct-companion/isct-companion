import { useRef } from "react";
import { Trash2 } from "lucide-react";
import { confirmAction } from "../../components/confirm";
import { notify } from "../../components/notifications/notify";
import type { Block, BlockAction } from "../../components/timetable/timetable";
import type { PlanState, YearPlan } from "../../generated/persistence";
import { t } from "../../i18n";
import type { Course, TermId } from "../../lib/model";
import type { WorkspaceOverview } from "../../platform/core-query";
import type { QueryState } from "../../platform/view-query";
import type { workspaceActions } from "../../store/workspace";
import { deleteOwnedCourse } from "./CourseEditors";
import { PLAN_STATES, type PlanActions } from "./usePlan";

const readNow = ({ pending, error, value }: QueryState<YearPlan>) =>
  pending || error ? undefined : value;

/**
 * Draft and course actions for the timetable's context menu and side panel.
 * Choosing a draft waits for the year's plan as read now and re-asks if the
 * classes it sets aside change while the confirmation dialog is open.
 */
export function useDraftActions({
  view,
  courses,
  courseTerm,
  readOnly,
  yearPlan,
  plan,
  closePanel,
  clearPanel,
  academicIntentOrThrow,
}: {
  view: WorkspaceOverview;
  courses: Course[];
  courseTerm: TermId;
  readOnly: boolean;
  yearPlan: QueryState<YearPlan>;
  plan: PlanActions;
  closePanel: (courseId: string) => () => void;
  clearPanel: () => void;
  academicIntentOrThrow: typeof workspaceActions.mutate;
}) {
  // Choosing a draft sets the other classes of its course chosen in the
  // year aside (Core's `setsAside`). It waits for the year's plan as read
  // now: not while it loads or refreshes, nor once it failed (retried from
  // its notice).
  const yearNow = useRef(yearPlan);
  yearNow.current = yearPlan;
  const canChoose = readNow(yearPlan) !== undefined;

  // Only a draft of the quarter on screen changes here; the school keeps its
  // own courses.
  const isDraft = (courseId: string) =>
    !readOnly &&
    view.term === courseTerm &&
    view.placements[courseId]?.planState != null;

  /** Only a draft leaves the plan here. */
  const planRemoval = (courseId: string) =>
    isDraft(courseId)
      ? () => plan.remove(courseId, courseTerm, closePanel(courseId))
      : undefined;

  /** Gives a draft a state. Chosen, it keeps the other classes of its
   * course chosen in the year as candidates: the person confirms the ones
   * the year's plan names now, and is asked again if they changed while
   * asked. Core checks the same ones and does both in one step. */
  const markDraft = async (
    courseId: string,
    title: string,
    state: PlanState,
  ) => {
    if (state !== "planned") return plan.mark(courseId, title, state);
    const asideNow = () => {
      const year = readNow(yearNow.current);
      return year && (year.setsAside[courseId] ?? []);
    };
    for (let ids = asideNow(); ids;) {
      const names = ids
        .map((id) => courses.find((item) => item.id === id)?.title ?? id)
        .join(" / ");
      if (
        ids.length &&
        !(await confirmAction(
          t("courses.chooseInstead", { title, others: names }),
          t("courses.chooseThisClass"),
        ))
      )
        return;
      const now = asideNow();
      if (now?.join() === ids.join())
        return plan.mark(courseId, title, state, { ids, names });
      ids = now;
    }
    notify.info(t("courses.choiceWaits"));
  };

  /** Deletes a course made by hand, once the person confirms. */
  const deleteMade = async (course: Course) => {
    if (
      !(await confirmAction(
        t("courses.deleteTitleThisCannotBe", { title: course.title }),
        t("common.delete"),
      ))
    )
      return;
    try {
      await deleteOwnedCourse(academicIntentOrThrow, course);
      closePanel(course.id)();
    } catch (error) {
      notify.error(error);
    }
  };

  const showOnTimetable = async (course: Course, on: boolean) => {
    if (
      !on &&
      view.placements[course.id]?.timetable?.kind === "lms" &&
      !(await confirmAction(
        t("courses.hideLmsTimetableTitle", { title: course.title }),
        t("courses.hideLmsTimetable"),
      ))
    )
      return;
    try {
      await academicIntentOrThrow({
        kind: "setCourseOnTimetable",
        courseId: course.id,
        onTimetable: on,
      });
      clearPanel();
    } catch (error) {
      notify.error(error);
    }
  };

  /** A course's right-click entries after its note's. The school's courses
   * have none. Every course the person made can be deleted: a draft leaves
   * the plan (with an Undo), a course made by hand is deleted once confirmed,
   * as from its editor. A draft also says what it is, the timetable's names
   * with the one it is now checked, and changes to another. */
  const courseActions = (block: Block): BlockAction[] => {
    const courseId = block.courseId ?? block.id;
    if (block.kind !== "course" || readOnly) return [];
    const placement = view.placements[courseId];
    const course = courses.find((item) => item.id === courseId);
    // A course made by hand goes whole, as its editor deletes it.
    const remove =
      course && placement?.owned
        ? () => void deleteMade(course)
        : planRemoval(courseId);
    const section = t("courses.planState");
    const states: BlockAction[] = isDraft(courseId)
      ? PLAN_STATES.map(({ state, short }) => ({
          label: t(short),
          section,
          current: state === placement?.planState,
          disabled: state === "planned" && !canChoose,
          run: () => void markDraft(courseId, block.title, state),
        }))
      : [];
    return remove
      ? [
          ...states,
          {
            label: t("common.delete"),
            icon: Trash2,
            danger: true,
            run: remove,
          },
        ]
      : states;
  };

  return {
    isDraft,
    canChoose,
    planRemoval,
    courseActions,
    markDraft,
    showOnTimetable,
  };
}

export type DraftActions = ReturnType<typeof useDraftActions>;
