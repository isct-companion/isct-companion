import { create } from 'zustand'

/** When Lecture Desk was last asked for every quarter's assignments. */
export const useAssignmentsRequest = create<{ at?: number }>(() => ({}))

export const assignmentsRequest = {
  open: () => useAssignmentsRequest.setState({ at: Date.now() }),
  clear: () => useAssignmentsRequest.setState({ at: undefined }),
}
