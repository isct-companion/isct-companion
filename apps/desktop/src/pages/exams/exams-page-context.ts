import { createContext, use, type ReactNode } from 'react'
import type { ExamSitePages, ExamUploadStart } from '@app/generated/persistence'
import type { ExamReaderState } from './use-exam-reader'

/** What the list column shows: the exams with their past papers, or one of
 * the two ScienceTokyoExam lists its foot leads to. */
export type Place = 'exams' | 'requests' | 'library'

/** What the page's lists and the rows in them share. */
interface ExamsPage {
  place: Place
  go: (place: Place) => void
  /** The paper open on the right. */
  reader: ExamReaderState
  openUpload: (start: ExamUploadStart) => void
  /** The website's pages, once Core named them. */
  site?: ExamSitePages
  /** Around the list column: an upload under its title, the account and the
   * partner's site at its foot. */
  uploadNotice: ReactNode
  foot: ReactNode
}

export const ExamsPageContext = createContext<ExamsPage | null>(null)

export function useExamsPage(): ExamsPage {
  const page = use(ExamsPageContext)
  if (!page) throw new Error('useExamsPage outside the Exams page')
  return page
}
