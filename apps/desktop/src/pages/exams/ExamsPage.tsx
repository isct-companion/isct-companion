import { useEffect, useRef, useState, type ReactNode } from 'react'
import { Box, Stack } from '@mantine/core'
import { useScheduleQuery } from '@app/api/core-query'
import { KeptPage } from '@app/components/KeptPage'
import { useEntrance } from '@app/hooks/use-entrance'
import { useSettings } from '@app/stores/settings'
import { ExamIndex } from './ExamIndex'
import { ExamsFoot } from './ExamsFoot'
import { LibraryList } from './LibraryList'
import { RequestList } from './RequestList'
import { UploadDialog } from './UploadDialog'
import { UploadProgress, UploadRecovery } from './UploadStatus'
import { forgetExams, readExamsAgain, useExamSite } from './exam-queries'
import { ExamsPageContext, type Place } from './exams-page-context'
import { useExamAccount } from './use-exam-account'
import type { ExamCourseEntry, ExamEntry } from './use-exam-index'
import { useExamUpload } from './use-exam-upload'

interface ExamsProps {
  active: boolean
  /** An exam the address names. */
  examEntry: ExamEntry | null
  /** A course opened at its past papers, anew for each key. */
  examCourse: ExamCourseEntry | null
}

/** Exams: the person's courses, each with its exams and its past papers from
 * ScienceTokyoExam. One list, so a course is looked for once. */
export function Exams({ active, examEntry, examCourse }: ExamsProps) {
  const { contentLanguage, locale } = useSettings()
  // The shell waits for this answer before it shows any page.
  const overview = useScheduleQuery({ kind: 'workspaceOverview', term: '' }).value
  const site = useExamSite(active)
  const [place, setPlace] = useState<Place>('exams')
  const upload = useExamUpload()
  const { account, pending, change } = useExamAccount(active, () => {
    setPlace('exams')
    forgetExams()
    upload.close()
  })
  const connected = account?.status === 'connected'

  // Core names subjects in the content language, which these two settings
  // decide (`approach/language-model`). When either changes, every view is read
  // again; the page keeps what it shows until then.
  const language = `${contentLanguage ?? 'auto'}:${locale}`
  const shownLanguage = useRef(language)
  useEffect(() => {
    if (shownLanguage.current === language) return
    shownLanguage.current = language
    if (connected) readExamsAgain()
  }, [language, connected])

  // An exam or course opened from elsewhere shows itself, not what was here.
  useEntrance(examEntry?.request, () => setPlace('exams'))
  useEntrance(examCourse?.key, () => setPlace('exams'))

  // The dialog says the same itself.
  let uploadNotice: ReactNode = null
  if (connected && !upload.dialog) {
    if (upload.running) uploadNotice = <UploadProgress status={account.upload} />
    else if (account.upload.phase === 'pending')
      uploadNotice = <UploadRecovery recover={upload.recover} />
  }

  return (
    <Stack
      component="section"
      variant="column"
      gap={0}
      data-exams
      data-active={active || undefined}
    >
      <ExamsPageContext
        value={{
          place,
          go: setPlace,
          openUpload: upload.start,
          site,
          uploadNotice: uploadNotice && (
            <Box px="space5" pt="space3">
              {uploadNotice}
            </Box>
          ),
          // Until Core answers for the account there is nothing to say.
          foot: account && (
            <ExamsFoot account={account} pending={pending} change={change} />
          ),
        }}
      >
        {/* Kept while a list from the foot is shown, with its fold and its
            search. */}
        <KeptPage visible={place === 'exams'}>
          {overview && (
            <ExamIndex
              active={active && place === 'exams'}
              connected={connected}
              term={overview.todayTerm}
              entry={examEntry}
              course={examCourse}
            />
          )}
        </KeptPage>
        {place === 'requests' && <RequestList />}
        {place === 'library' && <LibraryList />}
      </ExamsPageContext>
      {upload.dialog && connected && (
        <UploadDialog
          {...upload.dialog}
          running={upload.running}
          status={account.upload}
          send={upload.send}
          recover={upload.recover}
          close={upload.close}
        />
      )}
    </Stack>
  )
}
