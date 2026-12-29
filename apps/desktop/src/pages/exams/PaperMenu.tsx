import { Bookmark, BookmarkCheck, Download, Ellipsis, Flag, Trash2 } from 'lucide-react'
import { Fragment, useState } from 'react'
import { Menu } from '@mantine/core'
import { notifyDownload } from '@app/components/DownloadNotice'
import { IconButton } from '@app/components/ui'
import type { ExamChoices, ExamDocument } from '@app/generated/persistence'
import { t } from '@app/i18n'
import { pastExamActions } from '@app/stores/exam-actions'
import { ReportDialog } from './ExamDialogs'
import { documentLabel } from './exam-labels'
import { refreshLibrary, useExamLibrary } from './exam-queries'

/** The report form while it is open: its document and the reasons to pick. */
interface Report {
  id: string
  choices: ExamChoices
}

interface PaperMenuProps {
  /** One sitting's documents, or one alone. */
  documents: ExamDocument[]
  /** Takes the row's document off its list. */
  removal?: { label: string; run: () => Promise<void> }
}

/** What else can be done with past papers, at the end of their row. */
export function PaperMenu({ documents, removal }: PaperMenuProps) {
  const [report, setReport] = useState<Report>()
  const startReport = async (id: string) => {
    const choices = await pastExamActions.formChoices()
    if (choices) setReport({ id, choices })
  }
  return (
    <>
      <Menu position="bottom-end">
        <Menu.Target>
          <IconButton label={t('forms.moreOptions')}>
            <Ellipsis size={16} aria-hidden />
          </IconButton>
        </Menu.Target>
        <Menu.Dropdown>
          {documents.map((document, index) => (
            <Fragment key={document.id}>
              {index > 0 && <Menu.Divider />}
              {documents.length > 1 && <Menu.Label>{documentLabel(document)}</Menu.Label>}
              <PaperActions id={document.id} report={startReport} />
            </Fragment>
          ))}
          {removal && (
            <>
              <Menu.Divider />
              <Menu.Item
                color="danger"
                leftSection={<Trash2 size={14} aria-hidden />}
                onClick={() => void removal.run()}
              >
                {removal.label}
              </Menu.Item>
            </>
          )}
        </Menu.Dropdown>
      </Menu>
      {report && <ReportDialog {...report} close={() => setReport(undefined)} />}
    </>
  )
}

interface PaperActionsProps {
  id: string
  report: (id: string) => Promise<void>
}

function PaperActions({ id, report }: PaperActionsProps) {
  // Read once the menu opens: only the library says what is saved.
  const { library } = useExamLibrary()
  const saved = library?.saved.some((document) => document.id === id)
  const SavedIcon = saved ? BookmarkCheck : Bookmark

  const download = async () => {
    const copy = await pastExamActions.download(id)
    if (!copy) return
    notifyDownload(copy)
    refreshLibrary()
  }
  const toggleSaved = async () => {
    const now = await pastExamActions.setSaved(id, !saved)
    if (now !== undefined) refreshLibrary()
  }
  return (
    <>
      <Menu.Item
        leftSection={<Download size={14} aria-hidden />}
        onClick={() => void download()}
      >
        {t('examShare.download')}
      </Menu.Item>
      <Menu.Item
        leftSection={<SavedIcon size={14} aria-hidden />}
        disabled={!library || library.offline}
        onClick={() => void toggleSaved()}
      >
        {t(saved ? 'examShare.unsave' : 'examShare.save')}
      </Menu.Item>
      <Menu.Item
        leftSection={<Flag size={14} aria-hidden />}
        onClick={() => void report(id)}
      >
        {t('examShare.report')}
      </Menu.Item>
    </>
  )
}
