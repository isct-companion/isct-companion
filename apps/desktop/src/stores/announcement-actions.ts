import { workspaceActions } from './workspace'

export const announcementActions = {
  /** For good, on this device. */
  dismiss: (id: string) => workspaceActions.mutate({ kind: 'dismissAnnouncement', id }),
}
