import { keepPreviousData, useQuery } from '@tanstack/react-query'
import { useWindowEvent } from '@mantine/hooks'
import { deviceClient } from '@app/api/device-client'
import { useSubmissionGuard } from '@app/hooks/use-submission-guard'
import { t } from '@app/i18n'
import { errorText } from '@app/lib/error-text'
import { attempt, notify } from '@app/stores/notifications'
import { listNotes, moveNote, saveNote } from './files'
import type { OpenedContent } from './reading-state'
import type { Section } from './use-course-view'

export type CourseNotes = ReturnType<typeof useCourseNotes>

const folderOf = (section: Section) => `section-${section.id}`

const readNotes = async (courseId: string, folders: string[]) => {
  const notes = await listNotes(courseId, folders)
  return notes.sort((a, b) => a.id.localeCompare(b.id))
}

/** The notes kept on this device under a course's sections. */
export function useCourseNotes(
  courseId: string,
  sections: Section[],
  open: (content: OpenedContent) => void
) {
  const folders = sections.map(folderOf)
  const listing = useQuery(
    {
      queryKey: ['course-notes', courseId, folders],
      queryFn: () => readNotes(courseId, folders),
      // Files change outside the app too: read again whenever the page shows.
      staleTime: 0,
      placeholderData: keepPreviousData,
    },
    deviceClient
  )
  const creation = useSubmissionGuard()
  const refresh = () =>
    void deviceClient.invalidateQueries({ queryKey: ['course-notes', courseId] })
  useWindowEvent('course-storage-changed', refresh)

  /** Says that a note is gone; Undo puts it back and opens it. */
  const announceDeleted = (note: OpenedContent, section: string) => {
    refresh()
    const restore = async () => {
      await moveNote({ courseId, section }, note.id, true)
      refresh()
      open(note)
    }
    notify.undoable(t('lms.noteDeleted'), () => attempt(restore()))
  }
  /** Opens the section's note, made first when it has none. */
  const create = (section: Section) =>
    creation.run(async () => {
      const folder = folderOf(section)
      const [existing] = await readNotes(courseId, [folder])
      const note =
        existing ??
        (await saveNote({ courseId, section: folder }, '', `# ${section.title}\n\n`))
      refresh()
      open({
        id: note.id,
        title: existing?.name.trim() || `${section.title} · ${t('lms.note')}`,
        kind: 'note',
        section: folder,
      })
    })

  return {
    notes: listing.data ?? [],
    error: creation.error || (listing.error && errorText(listing.error)),
    creating: creation.busy,
    create,
    refresh,
    announceDeleted,
  }
}
