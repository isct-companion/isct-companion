import { create } from 'zustand'
import type { Course, PersonalEvent, TermId } from '@app/lib/model'

/** The timetable cell a new event was asked for: 1 = Monday, and the
 * teaching periods it spans. */
export interface EventSlot {
  day: number
  periods: [number, number]
}

interface CourseEditorsState {
  course: { course?: Course; term: TermId } | null
  event: { event?: PersonalEvent; term: TermId; slot?: EventSlot } | null
  addingTerm: boolean
}

/** Which course-planning editor is open. The shell keeps `CourseEditors`
 * mounted beside its retained pages, so an editor opened from Today shows
 * while the planner is hidden, and closing a page does not close it. */
export const useCourseEditors = create<CourseEditorsState>(() => ({
  course: null,
  event: null,
  addingTerm: false,
}))

const set = useCourseEditors.setState

export const courseEditors = {
  editCourse: (course: CourseEditorsState['course']) => set({ course }),
  editEvent: (event: CourseEditorsState['event']) => set({ event }),
  addTerm: (addingTerm: boolean) => set({ addingTerm }),
}
