import { useEffect, useState } from 'react'
import { Button, Card, Center, Divider, Stack, Text } from '@mantine/core'
import { FileView } from '@app/features/reader/FileView'
import { ReaderMessage, ReaderTools } from '@app/features/reader/ReaderPane'
import { t } from '@app/i18n'
import { downloadOnly, previewOf } from '@app/lib/file-types'
import { useCourseFile, type FileView as View, type OpenPage } from './course-file'
import { FileRow } from './file-row'
import { CardHead, FileActions, FileCard } from './FileCard'
import { previewKind } from './files'

interface FileListProps {
  title: string
  view: Extract<View, { state: 'folder' | 'archive' }>
  openFile?: (url: string, name: string) => void
}

function FileList({ title, view, openFile }: FileListProps) {
  return (
    <Stack gap={0} p="space10">
      <CardHead
        family={view.state}
        title={title}
        meta={t('lms.countFiles', { count: view.files.length })}
      />
      <Divider my="space6" />
      {view.files.map((file) => (
        <FileRow
          key={file.url}
          name={file.name}
          bytes={'bytes' in file ? file.bytes : undefined}
          onOpen={() => openFile?.(file.url, file.name)}
        />
      ))}
      {!view.files.length && (
        <Text size="sm" c="muted">
          {t('lms.thisFolderIsEmpty')}
        </Text>
      )}
    </Stack>
  )
}

/** Why a file already on disk is not shown here, when the card's own words
 * would not say it. */
const unshownNote = (view: View, expectedArchive: boolean) => {
  if (view.state !== 'ready') return undefined
  if (view.viewer === 'tooLarge') return t('lms.thisTextFileExceedsThe')
  return expectedArchive ? t('lms.thisArchiveIsTooLarge') : undefined
}

interface FilePreviewProps {
  url: string
  title: string
  courseId: string
  limit: number
  /** The item's own text is shown above; a school page is then offered
   * rather than replacing it. */
  inline?: boolean
  openPage: OpenPage
  /** Shows a page outside the school sites in the reader. */
  openWeb: (url: string) => void
  /** Opens one file of a folder or a ZIP in the reader. */
  openFile?: (url: string, name: string) => void
  /** Core answered a ZIP whose address did not say so: its files belong in
   * the outline, as a folder's do. True when the outline took it. */
  onArchive?: () => boolean
}

/**
 * Opens an item or link where Core says it belongs: a file previews when the
 * app can show it and gets the file card otherwise, a school page opens in
 * its signed-in view (`openPage`), an outside page in the reader's web view
 * (`openWeb`).
 */
export function FilePreview({
  url,
  title,
  courseId,
  limit,
  inline = false,
  openPage,
  openWeb,
  openFile,
  onArchive,
}: FilePreviewProps) {
  // A file of a type the reader cannot show waits for Download.
  const course = useCourseFile(url, courseId, limit, {
    download: !downloadOnly(url),
    readText: true,
  })
  const { view } = course
  const [handedOff, setHandedOff] = useState(false)
  useEffect(() => {
    if (inline) return
    if (view.state === 'page') openPage(view)
    else if (view.state === 'external') openWeb(view.url)
    else if (view.state === 'archive' && onArchive?.()) setHandedOff(true)
    // Opening replaces this preview; it runs once per answer.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [view, inline])

  const actions = <FileActions course={course} openPage={openPage} />
  if (view.state === 'loading')
    return (
      <>
        <ReaderTools>{actions}</ReaderTools>
        <ReaderMessage>{t('lms.loadingPreview')}</ReaderMessage>
      </>
    )
  if (view.state === 'page')
    return inline ? (
      <Button variant="subtle" onClick={() => openPage(view)}>
        {t('common.openInLMS')}
      </Button>
    ) : null
  if (view.state === 'external')
    return inline ? (
      <Button variant="subtle" onClick={() => openWeb(view.url)}>
        {t('lms.openPage')}
      </Button>
    ) : null
  if (view.state === 'archive' && handedOff) return null
  if (view.state === 'folder' || view.state === 'archive')
    return (
      <>
        {view.state === 'archive' && <ReaderTools>{actions}</ReaderTools>}
        <FileList title={title} view={view} openFile={openFile} />
      </>
    )

  // Before the file is on disk its address says whether it will preview;
  // once it is, Core's viewer does. A ZIP Core did not list (too many files,
  // too large, unreadable) and text over the limit open with another app.
  const expected = previewKind(url)
  const previewable =
    view.state === 'ready'
      ? view.viewer !== 'tooLarge' && previewOf(view.viewer) != null
      : Boolean(expected) && expected !== 'archive'
  const card = (
    <Center flex={1} mih={320} px="spaceGutter" py="space11">
      <Card w="100%" maw={460} p="space10">
        <FileCard
          course={course}
          title={title}
          openPage={openPage}
          previewable={previewable}
          note={unshownNote(view, expected === 'archive')}
        />
      </Card>
    </Center>
  )
  if (view.state !== 'ready') return card
  return (
    <FileView
      viewer={view.viewer}
      path={view.path}
      name={view.name}
      title={title}
      text={view.text}
      toolbar={actions}
      fallback={card}
      onBroken={() => course.fail('lms.thisImageCantBeDisplayed')}
    />
  )
}
