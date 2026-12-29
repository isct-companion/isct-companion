import { createContext, use, type ReactNode } from 'react'
import { useRecords, type ShellRecords } from '@app/api/records'

/** What most pages show, read once for the whole app. A record only one page
 * shows is read there, with `useRecords`. */
const SHARED_FIELDS = [
  'courses',
  'memberships',
  'events',
  'intensiveSchedules',
  'assignments',
  'gpaSummary',
  'importStatus',
  'syncStatus',
  'academicProfile',
  'lmsCourses',
] as const

/** Core sends these with every answer. */
type AlwaysSent =
  'settings' | 'deviceId' | 'terms' | 'selectedTerm' | 'reminderLeadOptions'
export type SharedRecords = Pick<
  ShellRecords,
  (typeof SHARED_FIELDS)[number] | AlwaysSent
>

export const useLoadSharedRecords = (enabled: boolean): SharedRecords | undefined =>
  useRecords(SHARED_FIELDS, enabled)

// A context, like the settings: the shell renders no page before the records
// are read, so a page never handles their absence.
const SharedRecordsContext = createContext<SharedRecords | null>(null)

interface SharedRecordsProviderProps {
  records: SharedRecords
  children: ReactNode
}

export function SharedRecordsProvider({ records, children }: SharedRecordsProviderProps) {
  return <SharedRecordsContext value={records}>{children}</SharedRecordsContext>
}

/** Courses, assignments, events and the other records every page may show. */
export function useSharedRecords(): SharedRecords {
  const records = use(SharedRecordsContext)
  if (!records) throw new Error('useSharedRecords outside SharedRecordsProvider')
  return records
}
