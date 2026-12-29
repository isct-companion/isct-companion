import { useState } from 'react'
import { FileText } from 'lucide-react'
import { Box, Button, Group, Stack, Text } from '@mantine/core'
import { ErrorBanner, FoldToggle, Skeleton } from '@app/components/ui'
import type {
  ExamChoices,
  ExamDocument,
  ExamSet,
  ExamSubjectPage,
} from '@app/generated/persistence'
import { t } from '@app/i18n'
import { pastExamActions } from '@app/stores/exam-actions'
import { RequestDialog } from './ExamDialogs'
import { Row, Rows } from './ExamList'
import { PaperMenu } from './PaperMenu'
import { documentLabel, occasionLabel, teacherLine } from './exam-labels'
import { chooseSubject, reloadSubject, type SubjectPapersState } from './exam-queries'
import { useExamsPage } from './exams-page-context'
import { useOpenPaper } from './use-open-paper'
import styles from './exams-page.module.scss'

interface QuietLineProps {
  children: string
}

function QuietLine({ children }: QuietLineProps) {
  return (
    <Text size="sm" c="muted" py="space4">
      {children}
    </Text>
  )
}

interface SubjectPapersProps {
  /** What the papers are cached by. */
  papersKey: string
  state?: SubjectPapersState
}

/** A course's past papers, or the subjects to choose from when it maps to
 * several. */
export function SubjectPapers({ papersKey, state }: SubjectPapersProps) {
  if (state?.failed)
    return (
      <ErrorBanner onRetry={() => reloadSubject(papersKey)}>
        {t('examShare.loadFailed')}
      </ErrorBanner>
    )
  if (state?.page) return <Sittings page={state.page} />
  if (!state?.subjects) return <Skeleton count={3} />
  if (!state.subjects.length) return <QuietLine>{t('examShare.noSubjects')}</QuietLine>
  return (
    <Rows>
      {state.subjects.map(({ code, name }) => (
        <Row
          key={code}
          title={name}
          meta={code}
          onClick={() => void chooseSubject(papersKey, code)}
        />
      ))}
    </Rows>
  )
}

interface SittingsProps {
  page: ExamSubjectPage
}

/** A subject's sittings: the person's own class's teachers first, the rest
 * behind one toggle, then a way to share or ask for what is missing. */
function Sittings({ page }: SittingsProps) {
  const { openUpload } = useExamsPage()
  /** The request form's choices while it is open. */
  const [requesting, setRequesting] = useState<ExamChoices>()
  const [othersOpen, setOthersOpen] = useState(false)
  // Core knows the person's class only when the subject came from a course.
  const grouped = page.classId !== null
  const mine = page.sets.filter((set) => !grouped || set.mine)
  const others = page.sets.filter((set) => grouped && !set.mine)

  return (
    <>
      {!page.sets.length && <QuietLine>{t('examShare.noDocuments')}</QuietLine>}
      {mine.length > 0 && <SetRows sets={mine} />}
      {others.length > 0 && (
        <>
          {!mine.length && <QuietLine>{t('examShare.noOwnTeacher')}</QuietLine>}
          <FoldToggle open={othersOpen} onToggle={() => setOthersOpen(!othersOpen)}>
            {t('examShare.otherTeachers', { count: others.length })}
          </FoldToggle>
          {othersOpen && <SetRows sets={others} />}
        </>
      )}
      <Group gap="space1" pt="space4">
        <Button
          variant="subtle"
          size="compact-sm"
          onClick={() => openUpload({ kind: 'subject', code: page.subject.code })}
        >
          {t('examShare.uploadHere')}
        </Button>
        <Button
          variant="subtle"
          size="compact-sm"
          onClick={() => void pastExamActions.formChoices().then(setRequesting)}
        >
          {t('examShare.newRequest')}
        </Button>
      </Group>
      {requesting && (
        <RequestDialog
          subject={page}
          choices={requesting}
          close={() => setRequesting(undefined)}
        />
      )}
    </>
  )
}

interface SetRowsProps {
  sets: ExamSet[]
}

function SetRows({ sets }: SetRowsProps) {
  return (
    <Stack component="ul" gap={0} className={styles.sets}>
      {sets.map((set) => (
        <SetRow key={set.documents[0]?.id} set={set} />
      ))}
    </Stack>
  )
}

interface SetRowProps {
  set: ExamSet
}

/** One sitting. The sitting is a label; each of its documents (question,
 * answer, …) is its own pill button. */
function SetRow({ set }: SetRowProps) {
  return (
    // The sitting keeps at least 12rem; when its documents do not fit beside
    // it they move to their own row instead of squeezing the title (CJK text
    // can break between any two glyphs).
    <Group component="li" gap="space2" className={styles.set}>
      <Group gap="space4" wrap="nowrap" flex="1 1 12rem" miw={0}>
        <FileText size={16} color="var(--accent)" aria-hidden />
        <Text>{set.academicYear ?? '—'}</Text>
        <Box miw={0}>
          <Text fw={600}>{occasionLabel(set, set.documents[0]?.fileName ?? '')}</Text>
          {set.showTeachers && (
            <Text size="xs" c="muted" truncate>
              {teacherLine(set)}
            </Text>
          )}
        </Box>
      </Group>
      <Group gap="space2" justify="flex-end" ml="auto">
        {set.documents.map((document) => (
          <PaperButton key={document.id} document={document} />
        ))}
        <PaperMenu documents={set.documents} />
      </Group>
    </Group>
  )
}

interface PaperButtonProps {
  document: ExamDocument
}

function PaperButton({ document }: PaperButtonProps) {
  const { opening, open } = useOpenPaper(document.id)
  return (
    <Button
      variant="light"
      color={document.role === 'answer' ? 'ok' : 'accent'}
      size="compact-sm"
      radius="xl"
      loading={opening}
      title={document.note ?? document.fileName}
      onClick={open}
    >
      {documentLabel(document)}
    </Button>
  )
}
