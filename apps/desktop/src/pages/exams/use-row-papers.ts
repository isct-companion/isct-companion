import { useState } from 'react'
import {
  useSubjectPapers,
  type SubjectAction,
  type SubjectPapersState,
  type WantedPapers,
} from './exam-queries'

/** What a row's past papers are read by; the same subject under two rows
 * (a quiz and the final) is read once. */
export interface RowPapers {
  key: string
  action: SubjectAction
}
export const coursePapers = (courseId: string): RowPapers => ({
  key: `course:${courseId}`,
  action: { kind: 'courseSubject', courseId },
})

/** One row of the list and the papers that unfold under it. */
export interface PapersRowState {
  id: string
  /** Absent where a row has nothing to unfold. */
  papersKey?: string
  papers?: SubjectPapersState
  /** How many there are, once the subject has answered. */
  count?: number
  open: boolean
}

interface RowPapersOptions {
  enabled: boolean
  /** The rows on screen that have papers, by row. */
  rows: ReadonlyMap<string, RowPapers>
  /** Courses read before any row opens, in this order. */
  upFront: string[]
  /** Whether a row the person has not folded or unfolded is open. */
  opensItself: (row: string) => boolean
}

/** Which rows are unfolded, and the past papers under them. */
export function useRowPapers({ enabled, rows, upFront, opensItself }: RowPapersOptions) {
  // The person's own fold of a row, which outranks the default.
  const [manual, setManual] = useState<Record<string, boolean>>({})
  /** The papers opened last, which "Open on web" follows. */
  const [latest, setLatest] = useState<string>()

  const isOpen = (row: string) => rows.has(row) && (manual[row] ?? opensItself(row))
  const openRows = [...rows.keys()].filter(isOpen)
  const wanted = new Map<string, WantedPapers>()
  for (const { key, action } of upFront.map(coursePapers))
    wanted.set(key, { action, open: false })
  for (const [row, { key, action }] of rows)
    if (isOpen(row)) wanted.set(key, { action, open: true })
  const papersOf = useSubjectPapers(enabled, wanted)

  const row = (id: string): PapersRowState => {
    const papersKey = rows.get(id)?.key
    const papers = papersKey === undefined ? undefined : papersOf(papersKey)
    const count = papers?.subjects?.length === 0 ? 0 : papers?.page?.sets.length
    return { id, papersKey, papers, count, open: isOpen(id) }
  }

  const toggle = (id: string) => {
    const opens = !isOpen(id)
    if (opens) setLatest(rows.get(id)?.key)
    setManual((all) => ({ ...all, [id]: opens }))
  }
  const unfold = (...ids: string[]) =>
    setManual((all) => ({ ...all, ...Object.fromEntries(ids.map((id) => [id, true])) }))

  return {
    row,
    papersOf,
    openRows,
    latest,
    forgetLatest: () => setLatest(undefined),
    toggle,
    unfold,
  }
}
