import { useState, type ReactNode } from 'react'
import { Anchor, NavLink, Text } from '@mantine/core'
import { t } from '@app/i18n'
import { downloadLimit } from '@app/lib/course-file-policy'
import { listsAsFolder } from '@app/lib/file-types'
import { attempt } from '@app/stores/notifications'
import { useSettings } from '@app/stores/settings'
import { pageOf, useCourseFile } from './course-file'
import { useCoursePage } from './course-page'
import { FileRow, megabytes } from './file-row'
import { openStoredFile } from './files'
import { FileTile, LmsIcon } from './LmsIcon'
import styles from './lms.module.scss'

interface FolderRowProps {
  title: string
  url: string
  /** A ZIP rather than an LMS folder (`InlineFolder`). */
  archive: boolean
  /** Names the LMS page a folder that cannot be listed opens instead: the
   * outermost folder's title. */
  pageTitle?: string
  open?: boolean
  onToggle?: () => void
}

/**
 * A folder in the outline, and a ZIP shown exactly as one: the folder tile,
 * its name and a chevron, its files listed under it while open
 * (`InlineFolder`). Without `open`/`onToggle` the row keeps its own state.
 */
export function FolderRow({
  title,
  url,
  archive,
  pageTitle = title,
  open,
  onToggle,
}: FolderRowProps) {
  const [own, setOwn] = useState(false)
  return (
    <NavLink
      className={styles.lmsFileRow}
      component="button"
      type="button"
      title={title}
      label={title}
      description={t('lms.folder')}
      leftSection={<FileTile family="folder" />}
      rightSection={<LmsIcon name="chevron" />}
      opened={open ?? own}
      onChange={onToggle ?? setOwn}
      childrenOffset="space10"
    >
      {/* Mounted only while open: it downloads a ZIP to list it. */}
      <InlineFolder url={url} archive={archive} pageTitle={pageTitle} />
    </NavLink>
  )
}

interface FolderNoteProps {
  children: ReactNode
  action?: ReactNode
  onAction?: () => void
}

function FolderNote({ children, action, onAction }: FolderNoteProps) {
  return (
    <Text size="sm" c="muted" px="space6" py="space4">
      {children}{' '}
      {action && (
        <Anchor component="button" type="button" onClick={onAction}>
          {action}
        </Anchor>
      )}
    </Text>
  )
}

interface InlineFolderProps {
  url: string
  /** A ZIP is downloaded to read its files, within the automatic limit. A
   * folder lists what Core kept or reads from the LMS. */
  archive: boolean
  pageTitle: string
}

/**
 * A folder's or a ZIP's files listed in the outline, under its own row, as
 * Core lists them (a folder's kept with it, else read from the LMS; a ZIP's
 * from the downloaded archive). Each file opens the way an outline item
 * does: previews in the reader, anything else as the popover card at the
 * clicked file.
 */
function InlineFolder({ url, archive, pageTitle }: InlineFolderProps) {
  const { course, reader } = useCoursePage()
  const limit = downloadLimit(useSettings())
  const folder = useCourseFile(url, course.id, limit, { download: archive })
  const { view } = folder
  if (view.state === 'loading') return <FolderNote>{t('common.loading')}</FolderNote>
  if (view.state === 'tooLarge')
    return (
      <FolderNote
        action={`${t('lms.download')} · ${megabytes(view.bytes)}`}
        onAction={folder.fetchNow}
      >
        {t('lms.largerThanTheAutomaticDownload', { size: megabytes(limit) })}
      </FolderNote>
    )
  if (view.state === 'ready')
    return (
      <FolderNote
        action={t('lms.openWithDefaultApp')}
        onAction={() => attempt(openStoredFile(view.path))}
      >
        {t('lms.thisArchiveIsTooLarge')}
      </FolderNote>
    )
  if (view.state !== 'folder' && view.state !== 'archive') {
    const page = pageOf(view)
    return (
      <FolderNote
        action={page && t('common.openInLMS')}
        onAction={() => page && reader.openPage(page, pageTitle)}
      >
        {t('lms.thisFolderCouldNotBe')}
      </FolderNote>
    )
  }
  if (!view.files.length) return <FolderNote>{t('lms.thisFolderIsEmpty')}</FolderNote>
  return view.files.map((file) =>
    listsAsFolder(file.url) ? (
      <FolderRow
        key={file.url}
        title={file.name}
        url={file.url}
        archive
        pageTitle={pageTitle}
      />
    ) : (
      <FileRow
        key={file.url}
        name={file.name}
        bytes={'bytes' in file ? file.bytes : undefined}
        onOpen={(row) => reader.openLink(file.url, file.name, row)}
      />
    )
  )
}
