import { Button, Divider, Group, Stack, Text, Title } from '@mantine/core'
import type { MaterialFailure, OpenedMaterial } from '@app/generated/persistence'
import { nativeOs } from '@app/api/desktop-bridge'
import { IconButton } from '@app/components/ui'
import { t, type MessageKey } from '@app/i18n'
import { extension, fileFamily, type FileFamily } from '@app/lib/file-types'
import { openExternalUrl } from '@app/platform/external-url'
import { attempt, notify } from '@app/stores/notifications'
import { byName, megabytes } from './file-row'
import { pageOf, type CourseFile, type FileView, type OpenPage } from './course-file'
import { FileTile, LmsIcon, type IconName } from './LmsIcon'
import { copyStoredFile, openMaterial, openStoredFile, shareStoredFile } from './files'
import styles from './lms.module.scss'

const revealLabel: MessageKey =
  nativeOs() === 'macos' ? 'web.showInFinder' : 'web.showInFolder'
// Only macOS and Windows have a system Copy and Share for a file (file_share.rs).
const systemShare = nativeOs() === 'macos' || nativeOs() === 'windows'

/** What a failure tells the person, in their language. */
const failureNote: Record<MaterialFailure, MessageKey> = {
  login: 'lmsFile.signInToTheLMS',
  network: 'lmsFile.theFileCouldNotBe',
  timeout: 'lmsFile.theFileCouldNotBe',
  cancelled: 'lmsFile.theFileCouldNotBe',
  denied:
    nativeOs() === 'windows'
      ? 'lms.windowsBlockedSavingToThe'
      : 'lms.theSystemBlockedSavingTo',
  invalid: 'lmsFile.thisCantBeShownHere',
  unresolved: 'lmsFile.thisCantBeShownHere',
}

/** The downloaded file an answer names: a file, or a ZIP shown as its files. */
const storedPath = (material: OpenedMaterial) =>
  material.state === 'ready' || material.state === 'archive'
    ? material.file.path
    : undefined

interface FileAction {
  text: MessageKey
  icon: IconName
  run: (button: HTMLElement) => void
}

interface FileActionsProps {
  course: CourseFile
  openPage: OpenPage
  /** In a file card: one labelled row per action, like a native menu. */
  menu?: boolean
}

/**
 * Secondary actions: Show in Finder, Copy and Share (once on disk), Open in
 * LMS, Open in browser.
 */
export function FileActions({ course, openPage, menu = false }: FileActionsProps) {
  const { url, courseId, view } = course
  const page = pageOf(view)
  const withStored = async (act: (path: string) => Promise<void>) => {
    const path = storedPath(await openMaterial(courseId, url, { download: true }))
    if (path) await act(path)
  }
  const copy = async (path: string) => {
    await copyStoredFile(path)
    notify.info(t('lms.fileCopied'))
  }
  const share = (button: HTMLElement) => {
    const { x, y, width, height } = button.getBoundingClientRect()
    attempt(withStored((path) => shareStoredFile(path, { x, y, width, height })))
  }

  const actions: FileAction[] = []
  if (view.state === 'ready' || view.state === 'archive') {
    // A file card offers it as its primary action instead.
    if (!menu)
      actions.push({
        text: 'lms.openWithDefaultApp',
        icon: 'open',
        run: () => attempt(withStored((path) => openStoredFile(path))),
      })
    actions.push({
      text: revealLabel,
      icon: 'folder',
      run: () => attempt(withStored((path) => openStoredFile(path, true))),
    })
    if (systemShare)
      actions.push(
        { text: 'lms.copyFile', icon: 'copy', run: () => attempt(withStored(copy)) },
        { text: 'common.share', icon: 'share', run: share }
      )
  }
  if (page)
    actions.push({ text: 'common.openInLMS', icon: 'page', run: () => openPage(page) })
  actions.push({
    text: 'common.openInBrowser',
    icon: 'external',
    run: () => attempt(openExternalUrl(url)),
  })

  return menu ? (
    <Stack gap={0}>
      {actions.map(({ text, icon, run }) => (
        <Button
          key={text}
          variant="subtle"
          color="ink"
          justify="start"
          leftSection={<LmsIcon name={icon} size={14} />}
          onClick={(event) => run(event.currentTarget)}
        >
          {t(text)}
        </Button>
      ))}
    </Stack>
  ) : (
    <Group variant="tools">
      {actions.map(({ text, icon, run }) => (
        <IconButton
          variant="tool"
          key={text}
          label={t(text)}
          onClick={(event) => run(event.currentTarget)}
        >
          <LmsIcon name={icon} />
        </IconButton>
      ))}
    </Group>
  )
}

interface CardHeadProps {
  family: FileFamily
  title: string
  meta?: string
}

/** What a file or page is, at the head of the card about it. */
export function CardHead({ family, title, meta }: CardHeadProps) {
  return (
    <Group gap="space6" wrap="nowrap">
      <FileTile family={family} large />
      <div className={styles.fileCardText}>
        <Title order={3} size="h2">
          {title}
        </Title>
        {meta && (
          <Text size="sm" c="muted">
            {meta}
          </Text>
        )}
      </div>
    </Group>
  )
}

interface PrimaryActionProps {
  course: CourseFile
  openPage: OpenPage
  previewable: boolean
}

/** The one thing to do next with the file. */
function PrimaryAction({ course, openPage, previewable }: PrimaryActionProps) {
  const { view } = course
  if (view.state === 'failed') {
    const { page, reason } = view
    if (page && reason === 'login')
      return <Button onClick={() => openPage(page)}>{t('lms.signInToLMS')}</Button>
    if (page && (reason === 'unresolved' || reason === 'invalid'))
      return <Button onClick={() => openPage(page)}>{t('common.openInLMS')}</Button>
    return <Button onClick={course.retry}>{t('common.retry')}</Button>
  }
  if (view.state === 'ready')
    return (
      <Button
        leftSection={<LmsIcon name="open" size={14} />}
        onClick={() => attempt(openStoredFile(view.path))}
      >
        {t('lms.openWithDefaultApp')}
      </Button>
    )
  const loading = view.state === 'loading'
  return (
    <Button
      disabled={loading}
      leftSection={<LmsIcon name="download" size={14} />}
      onClick={course.fetchNow}
    >
      {view.state === 'tooLarge'
        ? `${t(previewable ? 'lms.preview' : 'lms.download')} · ${megabytes(view.bytes)}`
        : t(loading ? 'common.downloading' : 'lms.download')}
    </Button>
  )
}

const noteOf = (view: FileView, limit: number) => {
  switch (view.state) {
    case 'failed':
      return t(view.note ?? failureNote[view.reason])
    case 'tooLarge':
      return t('lms.largerThanTheAutomaticDownload', { size: megabytes(limit) })
    case 'ready':
      return t('lms.savedInYourCourseFolder')
    default:
      return t('lms.thisFileTypeCantBe')
  }
}

interface FileCardProps {
  course: CourseFile
  title: string
  openPage: OpenPage
  previewable: boolean
  /** Said instead of what the file's state says. */
  note?: string
}

/** Name, size, state and one primary action for the file's current state. */
export function FileCard({ course, title, openPage, previewable, note }: FileCardProps) {
  const { url, view, limit } = course
  const failed = view.state === 'failed'
  // A downloaded file's own name knows its type; the LMS URL may not.
  const type = extension(view.state === 'ready' ? byName(view.name) : url)
  const size = view.state === 'tooLarge' && megabytes(view.bytes)
  return (
    <Stack gap="space6">
      <CardHead
        family={fileFamily(url)}
        title={title}
        meta={[type.toUpperCase(), size].filter(Boolean).join(' · ')}
      />
      <Text
        size="md"
        c={failed ? undefined : 'muted'}
        role={failed ? 'alert' : undefined}
      >
        {note ?? noteOf(view, limit)}
      </Text>
      <Divider />
      <Stack gap="space4">
        <PrimaryAction course={course} openPage={openPage} previewable={previewable} />
        <FileActions course={course} openPage={openPage} menu />
      </Stack>
    </Stack>
  )
}
