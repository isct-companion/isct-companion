import { create } from "zustand";
import type { Assignment, Course, PersonalEvent, TermId } from "../lib/model";

/** Which course-planning editor is open. The shell keeps `CourseEditors`
 * mounted beside its retained pages, so an editor opened from Today shows
 * while the planner is hidden, and closing a page does not close it. */
/** The timetable cell a new event was asked for: 1 = Monday, and the
 * teaching periods it spans. */
export type EventSlot = { day: number; periods: [number, number] };

type CourseEditorsState = {
  course: { course?: Course; term: TermId } | null;
  event: { event?: PersonalEvent; term: TermId; slot?: EventSlot } | null;
  /** A deadline the person adds (no assignment), for `courseId` when a
   * course page adds it, or edits. */
  deadline: { assignment?: Assignment; courseId?: string } | null;
  intensiveCourseId: string | null;
  addingTerm: boolean;
};

export const useCourseEditors = create<CourseEditorsState>(() => ({
  course: null,
  event: null,
  deadline: null,
  intensiveCourseId: null,
  addingTerm: false,
}));

const set = useCourseEditors.setState;

export const courseEditors = {
  editCourse: (course: CourseEditorsState["course"]) => set({ course }),
  editEvent: (event: CourseEditorsState["event"]) => set({ event }),
  editDeadline: (deadline: CourseEditorsState["deadline"]) => set({ deadline }),
  editIntensive: (intensiveCourseId: string | null) =>
    set({ intensiveCourseId }),
  addTerm: (addingTerm: boolean) => set({ addingTerm }),
};
