import { lazy, Suspense } from 'react'
import { Button, Stack, Text } from '@mantine/core'
import { ReaderMessage, ReaderTools } from '@app/features/reader/ReaderPane'
import { t } from '@app/i18n'
import type { CourseFolder } from './files'
import { useNoteDraft } from './use-note-draft'
import styles from './lms.module.scss'

const MarkdownDocument = lazy(() =>
  import('@app/features/reader/MarkdownDocument').then((m) => ({
    default: m.MarkdownDocument,
  }))
)

interface NoteEditorProps {
  context: CourseFolder
  id: string
  onSaved: () => void
  onDeleted?: () => void
}

export function NoteEditor({ context, id, onSaved, onDeleted }: NoteEditorProps) {
  const note = useNoteDraft({ context, id, onSaved, onDeleted })
  const { text, failure, deleting } = note
  const saveLabel = failure ? 'lms.retrySave' : 'common.save'
  return (
    <Stack gap={0} flex={1} mih={0} className={styles.lmsNoteEditor}>
      <ReaderTools>
        <Text component="span" size="sm" c="muted">
          {t('lms.localNoteStoredOnlyOn')}
        </Text>
        <Text
          component="span"
          size="sm"
          c={failure ? 'danger' : 'muted'}
          flex={1}
          miw={100}
          role="status"
        >
          {note.status}
        </Text>
        <Button
          variant="light"
          disabled={deleting}
          onClick={text === undefined ? note.reload : note.save}
        >
          {t(text === undefined ? 'common.retry' : saveLabel)}
        </Button>
        {onDeleted && (
          <Button
            variant="subtle"
            color="danger"
            disabled={deleting || text === undefined}
            onClick={note.remove}
          >
            {t(deleting ? 'lms.deleting' : 'lms.deleteNote')}
          </Button>
        )}
      </ReaderTools>
      {text !== undefined && (
        <Suspense fallback={<ReaderMessage>{t('lms.loadingEditor')}</ReaderMessage>}>
          <MarkdownDocument value={text} onChange={note.edit} />
        </Suspense>
      )}
    </Stack>
  )
}
