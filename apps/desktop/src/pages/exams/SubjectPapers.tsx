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
import { occasionLabel, roleName, teacherLine } from './exam-labels'
import { chooseSubject, reloadSubject, type SubjectPapersState } from './exam-queries'
import { useExamsPage } from './exams-page-context'
import styles from './exams-page.module.scss'

/** A document's role on its pill, with the number Core gives it when its
 * sitting holds several of that role. */
const roleLabel = (document: ExamDocument) =>
  [roleName(document.role, document.roleText) ?? t('examShare.file'), document.number]
    .filter(Boolean)
    .join(' ')

interface QuietLineProps {
  children: string
}

function QuietLine({ children }: QuietLineProps) {
  return (
    <Text size="sm" c="muted" px="space5" py="space4">
      {children}
    </Text>
  )
}

interface SubjectPapersProps {
  /** What the papers are cached by. */
  papersKey: string
  state?: SubjectPapersState
}

/** What unfolds under a row: its subject's papers, or the subjects to choose
 * from when a course maps to several. */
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
      <Group gap="space1" pt="space2" pb="space5">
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
 * answer, …) is its own pill button, and only the one being opened spins. */
function SetRow({ set }: SetRowProps) {
  const { reader } = useExamsPage()
  const current = set.documents.some(({ id }) => id === reader.reading)
  return (
    // The sitting keeps at least 12rem; when its documents do not fit beside
    // it they move to their own row instead of squeezing the title (CJK text
    // can break between any two glyphs).
    <Group
      component="li"
      gap="space2"
      className={styles.set}
      aria-current={current || undefined}
    >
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
          <Button
            key={document.id}
            variant={document.id === reader.reading ? 'outline' : 'light'}
            color={document.role === 'answer' ? 'ok' : 'accent'}
            size="compact-sm"
            radius="xl"
            aria-pressed={document.id === reader.reading}
            loading={document.id === reader.opening}
            title={document.note ?? document.fileName}
            onClick={() => void reader.open(document.id)}
          >
            {roleLabel(document)}
          </Button>
        ))}
      </Group>
    </Group>
  )
}
