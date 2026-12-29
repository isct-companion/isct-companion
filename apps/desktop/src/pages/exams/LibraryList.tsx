import { Library, Trash2 } from 'lucide-react'
import { Badge, EmptyState } from '@mantine/core'
import { TitleRow } from '@app/components/TitleRow'
import { confirmAction } from '@app/components/confirm'
import { ErrorBanner, IconButton, ListSection, Skeleton } from '@app/components/ui'
import type { ExamDocument } from '@app/generated/persistence'
import { t } from '@app/i18n'
import { pastExamActions } from '@app/stores/exam-actions'
import { Row, Rows, Workspace } from './ExamList'
import { ExamReader } from './ExamReader'
import { documentOccasion, roleName, subjectNames, teacherLine } from './exam-labels'
import { refreshLibrary, showLibrary, useExamLibrary } from './exam-queries'
import { useExamsPage } from './exams-page-context'
import styles from './exams-page.module.scss'

type Removal = 'removeDownload' | 'deleteSubmission'
/** The library's groups in their order, and what removes a document of one. */
const SECTIONS: { key: 'saved' | 'downloaded' | 'submitted'; removal?: Removal }[] = [
  { key: 'saved' },
  { key: 'downloaded', removal: 'removeDownload' },
  { key: 'submitted', removal: 'deleteSubmission' },
]

export function LibraryList() {
  const { reader } = useExamsPage()
  return (
    <Workspace
      place="library"
      list={<LibrarySections />}
      detail={
        reader.shown ? (
          <ExamReader />
        ) : (
          <>
            <TitleRow />
            <EmptyState icon={<Library />} description={t('examShare.pickDocument')} />
          </>
        )
      }
    />
  )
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
  const { reader } = useExamsPage()
  const { id, role } = document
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
      current={reader.reading === id}
      pending={reader.opening === id}
      onClick={() => void reader.open(id)}
      tool={removal && <RemoveButton id={id} removal={removal} />}
    />
  )
}

interface RemoveButtonProps {
  id: string
  removal: Removal
}

function RemoveButton({ id, removal }: RemoveButtonProps) {
  const { reader } = useExamsPage()
  const label = t(`examShare.${removal}`)
  const remove = async () => {
    if (!(await confirmAction(label, t('common.delete')))) return
    const library = await pastExamActions[removal](id)
    if (!library) return
    if (reader.reading === id) reader.close()
    void showLibrary(library)
  }
  return (
    <IconButton label={label} className={styles.rowTool} onClick={() => void remove()}>
      <Trash2 size={16} aria-hidden />
    </IconButton>
  )
}
