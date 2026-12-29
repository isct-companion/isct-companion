import { useEffect, useRef, useState } from 'react'
import { useDebouncedCallback, useWindowEvent } from '@mantine/hooks'
import { t } from '@app/i18n'
import { errorText } from '@app/lib/error-text'
import { moveNote, readNote, saveNote, type CourseFolder } from './files'
import { clearRecovery, readRecovery, writeRecovery } from './note-recovery'

interface NoteDraftOptions {
  context: CourseFolder
  id: string
  onSaved: () => void
  onDeleted?: () => void
}

/** A note's live draft: read once, saved a moment after each edit and when the
 * editor goes away, and kept as a recovery draft until a save lands. Read here
 * rather than from the query cache, since the draft is newer than the file. */
export function useNoteDraft({ context, id, onSaved, onDeleted }: NoteDraftOptions) {
  const [text, setText] = useState<string>()
  const [status, setStatus] = useState(() => t('common.loading'))
  const [failure, setFailure] = useState(false)
  const [attempt, setAttempt] = useState(0)
  const [deleting, setDeleting] = useState(false)
  const removed = useRef(false)
  const draft = useRef({ text: '', dirty: false })
  const mounted = useRef(true)
  const loadedNote = useRef<string | undefined>(undefined)
  const savedCallback = useRef(onSaved)
  savedCallback.current = onSaved
  const autosave = useDebouncedCallback(() => void flush(), 800)

  const fail = (error: unknown) => {
    setStatus(errorText(error))
    setFailure(true)
  }
  const flush = async () => {
    autosave.cancel()
    if (removed.current || !draft.current.dirty) return
    const value = draft.current.text
    draft.current.dirty = false
    if (mounted.current) setStatus(t('settings.studyProfile.saving'))
    try {
      await saveNote(context, id, value)
      savedCallback.current()
      if (draft.current.text !== value) return
      if (!draft.current.dirty) {
        try {
          clearRecovery(id)
        } catch {
          /* Optional recovery storage. */
        }
      }
      if (!mounted.current) return
      setStatus(t('lms.savedLocally'))
      setFailure(false)
    } catch (error) {
      draft.current.dirty = true
      if (mounted.current) fail(error)
      // Retain a recovery draft even when disk is full or a folder is unavailable.
      try {
        writeRecovery(id, draft.current.text)
      } catch {
        /* UI keeps the draft. */
      }
    }
  }
  useEffect(() => {
    mounted.current = true
    const noteKey = JSON.stringify([id, context.courseId, context.section, attempt])
    let cancelled = false
    const load = async () => {
      setText(undefined)
      setFailure(false)
      setStatus(t('common.loading'))
      try {
        const file = await readNote(context, id)
        if (cancelled) return
        if (file.text == null) throw new Error(t('lms.thisNoteExceedsThe1'))
        const recovery = readRecovery(id)
        const value = recovery ?? file.text
        loadedNote.current = noteKey
        draft.current = { text: value, dirty: recovery !== null }
        setText(value)
        setStatus(t(recovery !== null ? 'lms.recoveredUnsavedDraft' : 'lms.savedLocally'))
      } catch (error) {
        if (!cancelled) fail(error)
      }
    }
    // Revealing an Activity must keep the live draft, even while its save is pending.
    if (loadedNote.current !== noteKey) void load()
    return () => {
      cancelled = true
      mounted.current = false
      void flush()
    }
    // A tab is keyed by note ID; context is fixed for its lifetime.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [id, context.courseId, context.section, attempt])
  useWindowEvent('pagehide', () => void flush())

  const edit = (value: string) => {
    if (removed.current) return
    draft.current = { text: value, dirty: true }
    writeRecovery(id, value)
    setText(value)
    setStatus(t('lms.unsavedChanges'))
    autosave()
  }
  const remove = async () => {
    autosave.cancel()
    removed.current = true
    setDeleting(true)
    try {
      if (draft.current.dirty) await saveNote(context, id, draft.current.text)
      await moveNote(context, id)
      clearRecovery(id)
      onDeleted?.()
    } catch (error) {
      removed.current = false
      fail(error)
      setDeleting(false)
    }
  }
  return {
    /** Undefined until the note is read. */
    text,
    status,
    failure,
    deleting,
    edit,
    save: () => void flush(),
    reload: () => setAttempt((count) => count + 1),
    remove: () => void remove(),
  }
}
