import { Library } from 'lucide-react'
import { Badge, EmptyState } from '@mantine/core'
import { confirmAction } from '@app/components/confirm'
import { ErrorBanner, ListSection, Skeleton } from '@app/components/ui'
import type { ExamDocument } from '@app/generated/persistence'
import { t } from '@app/i18n'
import { pastExamActions } from '@app/stores/exam-actions'
import { Row, Rows, Workspace } from './ExamList'
import { PaperMenu } from './PaperMenu'
import { documentOccasion, roleName, subjectNames, teacherLine } from './exam-labels'
import { refreshLibrary, showLibrary, useExamLibrary } from './exam-queries'
import { useOpenPaper } from './use-open-paper'

type Removal = 'removeDownload' | 'deleteSubmission'
/** The library's groups in their order, and what removes a document of one. */
const SECTIONS: { key: 'saved' | 'downloaded' | 'submitted'; removal?: Removal }[] = [
  { key: 'saved' },
  { key: 'downloaded', removal: 'removeDownload' },
  { key: 'submitted', removal: 'deleteSubmission' },
]

export function LibraryList() {
  return <Workspace place="library" list={<LibrarySections />} />
}

function LibrarySections() {
  const { library, failed } = useExamLibrary()
  if (!library)
    return failed ? (
      <ErrorBanner onRetry={refreshLibrary}>{t('examShare.loadFailed')}</ErrorBanner>
    ) : (
      <Skeleton count={6} />
    )
  const sections = SECTIONS.map((section) => ({
    ...section,
    documents: library[section.key],
  })).filter(({ documents }) => documents.length > 0)
  return (
    <>
      {library.offline && (
        <ErrorBanner onRetry={refreshLibrary}>
          {t('examShare.libraryUnavailable')}
        </ErrorBanner>
      )}
      {!sections.length && (
        <EmptyState
          size="sm"
          icon={<Library />}
          description={t('examShare.emptyLibrary')}
        />
      )}
      {sections.map(({ key, removal, documents }) => (
        <ListSection key={key} heading={t(`examShare.${key}`)}>
          <Rows>
            {documents.map((document) => (
              <DocumentRow key={document.id} document={document} removal={removal} />
            ))}
          </Rows>
        </ListSection>
      ))}
    </>
  )
}

interface DocumentRowProps {
  document: ExamDocument
  removal?: Removal
}

function DocumentRow({ document, removal }: DocumentRowProps) {
  const { id, role } = document
  const { opening, open } = useOpenPaper(id)
  const remove = async () => {
    if (!removal) return
    const confirmed = await confirmAction(t(`examShare.${removal}`), t('common.delete'))
    const library = confirmed && (await pastExamActions[removal](id))
    if (library) void showLibrary(library)
  }
  const facts = [
    [document.academicYear, documentOccasion(document)].filter(Boolean).join(' '),
    teacherLine(document),
    document.note,
  ]
  return (
    <Row
      title={subjectNames(document)}
      tag={
        role && (
          <Badge color={role === 'answer' ? 'ok' : 'muted'}>
            {roleName(role, document.roleText)}
          </Badge>
        )
      }
      meta={facts.filter(Boolean).join(' · ')}
      pending={opening}
      onClick={open}
      tool={
        <PaperMenu
          documents={[document]}
          removal={removal && { label: t(`examShare.${removal}`), run: remove }}
        />
      }
    />
  )
}
