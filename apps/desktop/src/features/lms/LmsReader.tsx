import { lazy, Suspense, type ReactNode } from 'react'
import { Divider, Stack, Text, Title } from '@mantine/core'
import clsx from 'clsx'
import { Syllabus } from '@app/features/courses/Syllabus'
import { ReaderMessage, ReaderPane } from '@app/features/reader/ReaderPane'
import readerStyles from '@app/features/reader/reader.module.scss'
import { t } from '@app/i18n'
import { formatTimestamp } from '@app/lib/civil-date'
import { downloadLimit } from '@app/lib/course-file-policy'
import { useSettings } from '@app/stores/settings'
import { safeUrl } from './content'
import { useCoursePage } from './course-page'
import { CourseText } from './CourseText'
import { openedPost } from './ForumActivity'
import { OfficialLmsView } from './OfficialLmsView'
import type { OpenedContent } from './reading-state'
import type { CourseNotes } from './use-course-notes'

const FilePreview = lazy(() =>
  import('./FilePreview').then((m) => ({ default: m.FilePreview }))
)
const NoteEditor = lazy(() =>
  import('./NoteEditor').then((m) => ({ default: m.NoteEditor }))
)

interface DocumentProps {
  opened: OpenedContent
}

function Announcement({ opened }: DocumentProps) {
  const { locale } = useSettings()
  const { view, original } = useCoursePage()
  const post = openedPost(view.sections, opened)
  return (
    <div className={readerStyles.lmsDocument}>
      <Text size="xs" c="muted">
        {formatTimestamp(post?.postedAt, locale)}
      </Text>
      <Title order={2} size="h1">
        {opened.title}
      </Title>
      <Divider my="space8" />
      {post && (
        <CourseText
          html={(original ? post.body.original : null) ?? post.body.preferred}
        />
      )}
    </div>
  )
}

interface NoteProps extends DocumentProps {
  notes: CourseNotes
}

function Note({ opened, notes }: NoteProps) {
  const { course, reader } = useCoursePage()
  const { section } = opened
  if (!section) return null
  const deleted = () => {
    reader.close()
    notes.announceDeleted(opened, section)
  }
  return (
    <Suspense fallback={<ReaderMessage>{t('lms.loadingEditor')}</ReaderMessage>}>
      <NoteEditor
        key={opened.id}
        id={opened.id}
        context={{ courseId: course.id, section }}
        onSaved={notes.refresh}
        onDeleted={deleted}
      />
    </Suspense>
  )
}

/** An item of the course, or a link in its texts: the item's own text, then
 * what its address opens as. */
function CourseItem({ opened }: DocumentProps) {
  const limit = downloadLimit(useSettings())
  const { course, view, reader, original } = useCoursePage()
  const material = opened.kind === 'material' ? view.materials.get(opened.id) : undefined
  const text = material && view.content?.materialReaderHtml?.[material.id]
  const body = text
    ? ((original ? text.original : null) ?? text.preferred)
    : view.sections
        .flatMap((section) => section.items)
        .find((item) => item.materialId === material?.id)?.bodyHtml
  // The item's own address, as Core's read models pick it; Core decides what
  // it opens as (`open_material`).
  const url = safeUrl(
    material?.url ||
      material?.resourceUrl ||
      (opened.kind === 'link' ? opened.url : undefined)
  )
  return (
    <Stack
      gap={0}
      className={clsx(readerStyles.lmsDocument, readerStyles.lmsFileDocument)}
    >
      {body && <CourseText html={body} />}
      {!url && material && !body && (
        <ReaderMessage>{t('lms.noContentInThisSection')}</ReaderMessage>
      )}
      {url && (
        <Suspense fallback={<ReaderMessage>{t('lms.loadingPreview')}</ReaderMessage>}>
          <FilePreview
            key={url}
            url={url}
            title={opened.title}
            courseId={course.id}
            limit={limit}
            inline={Boolean(body)}
            openPage={(page) => reader.openPage(page, opened.title)}
            openWeb={(page) => reader.openWebPage(page, opened.title)}
            onArchive={() => reader.archiveInOutline(opened)}
            openFile={(fileUrl, name) =>
              reader.open({
                id: `link:${fileUrl}`,
                title: name,
                kind: 'link',
                url: fileUrl,
              })
            }
          />
        </Suspense>
      )}
    </Stack>
  )
}

interface LmsReaderProps {
  opened: OpenedContent
  active: boolean
  titleStart?: ReactNode
  notes: CourseNotes
}

/** What was opened from the outline, beside it. */
export function LmsReader({ opened, active, titleStart, notes }: LmsReaderProps) {
  const { view, reader } = useCoursePage()
  // The course's own syllabus reads as it is now: Core's address follows the
  // content language and its title the UI language. What was saved when it
  // opened is only the fallback until the course detail arrives.
  const ownSyllabus = opened.id === 'syllabus'
  const title = ownSyllabus ? t('common.syllabus') : opened.title
  const syllabusUrl = (ownSyllabus && view.courseDetail?.syllabusUrl) || opened.url

  const document = () => {
    switch (opened.kind) {
      case 'official':
        return opened.url && <OfficialLmsView url={opened.url} active={active} />
      case 'announcement':
        return <Announcement opened={opened} />
      case 'syllabus':
        return (
          <Stack gap={0} className={readerStyles.lmsDocument}>
            <Syllabus key={syllabusUrl} url={syllabusUrl} embedded />
          </Stack>
        )
      case 'note':
        return <Note opened={opened} notes={notes} />
      default:
        return <CourseItem opened={opened} />
    }
  }
  return (
    <ReaderPane title={title} titleStart={titleStart} close={reader.close}>
      {/* Hidden readers release their documents; the official view keeps its webview. */}
      {(active || opened.kind === 'official') && document()}
    </ReaderPane>
  )
}
