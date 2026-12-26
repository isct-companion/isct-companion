import { useState } from "react";
import { notify } from "../../components/notifications/notify";
import { t, type MessageKey } from "../../i18n";
import type {
  AdoptedDraft,
  PlanEdit,
  PlanMove,
  PlanState,
  YearChoices,
  YearPlan,
} from "../../generated/persistence";
import {
  classLabel,
  scheduleText,
  type FinderCourse,
} from "../../lib/course-query";
import {
  yearChoices,
  yearPlan,
  type FinderRowView,
} from "../../platform/finder-query";
import { useCoreView } from "../../platform/view-query";
import type { workspaceActions } from "../../store/workspace";
import { editPlan } from "../../store/plan-edits";
import { termLabel, termYear } from "../../lib/academic";

/** What the quarters of `term`'s year add up to, for the credits bar, the
 * years a course can be planned into, and how its trial drafts stand: one
 * read for every quarter of the year. */
export function useYearPlan(term: string, enabled = true) {
  const year = termYear(term);
  return useCoreView<YearPlan>(
    ["yearPlan", year],
    () => yearPlan({ term: `${year}-1Q` }),
    enabled,
  );
}

/** The clashes of `term`'s year with their ways out, and where each draft can
 * move or change class: one read for the clash list and a draft's panel. Core
 * weighs every other year of study for it, so it is read only while one of
 * them is open. */
export function useYearChoices(term: string, enabled = true) {
  return useCoreView<YearChoices>(
    ["yearChoices", term],
    () => yearChoices({ term }),
    enabled,
  );
}

/** A draft's states, in the order offered: chosen for the plan, kept as a
 * candidate, attended without registering. `short` names the state, as the
 * timetable tags it, and `done` is what the notice says once it is set. */
export const PLAN_STATES = [
  {
    state: "planned",
    short: "timetable.planned",
    done: "courses.candidateChosen",
  },
  {
    state: "candidate",
    short: "timetable.candidate",
    done: "courses.candidateMarked",
  },
  {
    state: "attending",
    short: "timetable.attending",
    done: "courses.attendingMarked",
  },
] as const satisfies readonly {
  state: PlanState;
  short: MessageKey;
  done: MessageKey;
}[];

/** What an add put where: each course with the year, quarters and times it
 * landed in, so one added by mistake can be found. */
const addedText = (rows: FinderRowView[], termId: string) => {
  const year = termYear(termId);
  const [row] = rows;
  return rows.length === 1 && row
    ? t("courses.addedOne", {
        title: row.course.title,
        where: `${year} ${row.course.quarters.join("·")} ${scheduleText(row.course)}`,
      })
    : t("courses.addedMany", {
        count: rows.length,
        titles: rows.map((item) => item.course.title).join("、"),
      });
};

/**
 * Every change the planner makes to the plan. Each is one step of Core's
 * plan history (`editPlan`), so Undo takes it back whole, and each says what
 * it did with an Undo of its own. One `busy` flag covers the step running.
 */
export function usePlanActions(
  mutate: typeof workspaceActions.mutate,
  term: string,
) {
  const [busy, setBusy] = useState(false);
  const step = async (edit: PlanEdit, message?: string) => {
    setBusy(true);
    try {
      return await editPlan(mutate, edit, message);
    } finally {
      setBusy(false);
    }
  };
  /** Runs a step from a button: a failure shows, and `then` runs after one
   * that went through. */
  const run = (edit: PlanEdit, message: string, then?: () => void) =>
    void step(edit, message).then(then, notify.error);

  // Core checks each draft again and leaves one changed since; when it
  // left them all, there is no step and the person is told why.
  const adoption = async (drafts: AdoptedDraft[]) => {
    const done = await step(
      { kind: "adopt", termId: term, drafts },
      t("courses.trial.adopted"),
    );
    if (done === null) notify.info(t("courses.trial.stale"));
  };
  const added = (rows: FinderRowView[], termId: string, message: string) =>
    step(
      {
        kind: "add",
        termId,
        offerings: rows.map(({ course }) => ({ id: course.id })),
        // Picked from the year on screen's results, whichever year they go
        // to: Core checks each is still a class of its timetable.
        pickedIn: termYear(term),
      },
      message,
    );
  return {
    busy,
    /** Plans the rows in `termId` (the quarter on screen unless another
     * year is chosen); each lands in its own quarters of that year. */
    add: (rows: FinderRowView[], termId = term) =>
      added(rows, termId, addedText(rows, termId)),
    addRequired: (rows: FinderRowView[]) =>
      added(rows, term, t("courses.required.added", { count: rows.length })),
    remove: (courseId: string, termId = term, then?: () => void) =>
      run(
        { kind: "remove", courseIds: [courseId], termId },
        t("courses.coursePlanRemoved"),
        then,
      ),
    moveTo: (
      courseId: string,
      title: string,
      move: PlanMove,
      to: string,
      then?: () => void,
    ) =>
      run(
        {
          kind: "replace",
          courseId,
          termId: move.draftTerm,
          offeringId: move.offeringId,
          toTermId: to,
        },
        t("courses.clashGroups.moved", { title, term: termLabel(to) }),
        then,
      ),
    /** Swaps a draft for another class of its course, in the draft's year;
     * it keeps its state and note. */
    changeClass: (
      courseId: string,
      title: string,
      course: FinderCourse,
      draftTerm = term,
      then?: () => void,
    ) =>
      run(
        {
          kind: "replace",
          courseId,
          termId: draftTerm,
          offeringId: course.id,
          toTermId: draftTerm,
        },
        t("courses.clashGroups.classChanged", {
          title,
          to: classLabel(course),
        }),
        then,
      ),
    /** Gives a draft a state. Choosing it names the classes of its course
     * it keeps as candidates (Core's `setsAside`, as the person confirmed
     * them), which Core checks before it does both. */
    mark: (
      courseId: string,
      title: string,
      state: PlanState,
      aside?: { ids: string[]; names: string },
    ) =>
      run(
        { kind: "mark", courseId, termId: term, state, setsAside: aside?.ids },
        aside?.names
          ? t("courses.chosenInstead", { title, others: aside.names })
          : t(PLAN_STATES.find((item) => item.state === state)!.done, {
              title,
            }),
      ),
    /** Makes trial drafts drafts of their own year's classes, each with its
     * state and note. */
    adopt: (drafts: AdoptedDraft[], then?: () => void) =>
      void adoption(drafts).then(then, notify.error),
  };
}

export type PlanActions = ReturnType<typeof usePlanActions>;
