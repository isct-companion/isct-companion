import { create } from 'zustand'

interface SessionReviewState {
  /** The review a timetable block named, or the list of all that wait. */
  opened: { id?: string } | null
}

/** Which waiting class change is being decided. The shell keeps the dialog
 * beside its retained pages: Today, the calendar and Exams all open it. */
export const useOpenSessionReview = create<SessionReviewState>(() => ({ opened: null }))

const set = useOpenSessionReview.setState

export const sessionReview = {
  open: (id?: string) => set({ opened: { id } }),
  close: () => set({ opened: null }),
}
