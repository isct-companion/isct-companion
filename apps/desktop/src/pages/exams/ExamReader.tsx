import { useState } from 'react'
import {
  Bookmark,
  BookmarkCheck,
  Download,
  Flag,
  SquareArrowOutUpRight,
} from 'lucide-react'
import { Badge, EmptyState, Group, Loader, Stack } from '@mantine/core'
import clsx from 'clsx'
import { desktopBridge } from '@app/api/desktop-bridge'
import { notifyDownload } from '@app/components/DownloadNotice'
import { TitleRow } from '@app/components/TitleRow'
import { ErrorBanner, IconButton } from '@app/components/ui'
import { FileView } from '@app/features/reader/FileView'
import { ReaderPane, ReaderTools } from '@app/features/reader/ReaderPane'
import styles from '@app/features/reader/reader.module.scss'
import type { ExamChoices, ExamLocalDocument } from '@app/generated/persistence'
import { t } from '@app/i18n'
import { pastExamActions } from '@app/stores/exam-actions'
import { attempt, notify } from '@app/stores/notifications'
import { ReportDialog } from './ExamDialogs'
import { documentTitle } from './exam-labels'
import { refreshLibrary } from './exam-queries'
import { useExamsPage } from './exams-page-context'

/** The paper open on the right, or the sign that another one is coming. */
export function ExamReader() {
  const { file, opening, reading } = useExamsPage().reader
  if (opening && opening !== reading)
    return (
      <>
        <TitleRow />
        <EmptyState
          role="status"
          icon={<Loader size={20} />}
          description={t('examShare.opening')}
        />
      </>
    )
  return file && <PaperView key={reading} file={file} />
}

interface PaperViewProps {
  file: ExamLocalDocument
}

/** The opened document in the shared LMS reader frame, with its own tools.
 * Every type Core accepts shows here; the system application is one of
 * the tools. */
function PaperView({ file }: PaperViewProps) {
  const { reader } = useExamsPage()
  /** The report form's choices while it is open. */
  const [reporting, setReporting] = useState<ExamChoices>()
  const [saving, setSaving] = useState(false)
  const [downloading, setDownloading] = useState(false)
  const { document, path, offline } = file
  const title = documentTitle(document)

  // Keeps the opened version for offline use, then saves a copy to
  // Downloads under the name Core gives it.
  const download = async () => {
    setDownloading(true)
    try {
      if (!file.downloaded && !offline) {
        const changed = await desktopBridge.examRetainFile(document.id, path)
        reader.change(document.id, (current) =>
          current.path === path ? { ...current, downloaded: true } : current
        )
        if (changed) refreshLibrary()
      }
      // This save belongs to the click, even if its reader has since closed.
      notifyDownload(await desktopBridge.examSaveCopy(document.id, path))
    } catch (error) {
      notify.error(error)
    } finally {
      setDownloading(false)
    }
  }
  const toggleSaved = async () => {
    setSaving(true)
    const saved = await pastExamActions.setSaved(document.id, !file.saved)
    setSaving(false)
    if (saved === undefined) return
    reader.change(document.id, (current) => ({ ...current, saved }))
    if (saved !== file.saved) refreshLibrary()
  }

  const SavedIcon = file.saved ? BookmarkCheck : Bookmark
  const toolbar = (
    <Group variant="tools">
      {offline && <Badge>{t('examShare.offline')}</Badge>}
      <IconButton
        variant="tool"
        label={t('common.openInDefaultApp')}
        onClick={() => attempt(desktopBridge.examOpenFile(path))}
      >
        <SquareArrowOutUpRight size={16} aria-hidden />
      </IconButton>
      <IconButton
        variant="tool"
        label={t('examShare.download')}
        disabled={downloading}
        onClick={() => void download()}
      >
        <Download size={16} aria-hidden />
      </IconButton>
      {file.saved !== null && (
        <IconButton
          variant="tool"
          label={t(file.saved ? 'examShare.unsave' : 'examShare.save')}
          aria-pressed={file.saved}
          disabled={offline || saving}
          onClick={() => void toggleSaved()}
        >
          <SavedIcon size={16} aria-hidden />
        </IconButton>
      )}
      <IconButton
        variant="tool"
        label={t('examShare.report')}
        disabled={offline}
        onClick={() => void pastExamActions.formChoices().then(setReporting)}
      >
        <Flag size={16} aria-hidden />
      </IconButton>
    </Group>
  )
  return (
    <ReaderPane title={title} close={reader.close}>
      <Stack gap={0} className={clsx(styles.lmsDocument, styles.lmsFileDocument)}>
        <FileView
          key={path}
          viewer={file.viewer}
          path={path}
          name={document.fileName}
          title={title}
          toolbar={toolbar}
          fallback={
            <>
              <ReaderTools>{toolbar}</ReaderTools>
              <ErrorBanner>
                {t(
                  file.viewer === 'tooLarge'
                    ? 'lms.thisTextFileExceedsThe'
                    : 'lms.thisFileTypeCantBe'
                )}
              </ErrorBanner>
            </>
          }
        />
      </Stack>
      {reporting && (
        <ReportDialog
          id={document.id}
          choices={reporting}
          close={() => setReporting(undefined)}
        />
      )}
    </ReaderPane>
  )
}
