import { invoke } from '@app/api/native-error'
import { nativeOs, type NativeOs } from '@app/api/desktop-bridge'
import type { LocalFile, OpenedMaterial } from '@app/generated/persistence'

/** Where a note lives: a section of a course; Core names the course's folder. */
export type CourseFolder = { courseId: string; section: string }
/** Writes to one note run one after another. */
const queues = new Map<string, Promise<unknown>>()
const key = (context: CourseFolder, id: string) =>
  `${context.courseId}/${context.section}/${id}`

/**
 * The app URI a page loads a course file from (`lms_protocol.rs`): Core
 * serves the file of `source` for the course `courseId`.
 */
export const lmsFileUrl = (
  source: string,
  courseId: string,
  options: { download?: boolean; foreground?: boolean; os?: NativeOs } = {}
) => {
  // WebView2 only serves custom schemes over http://<scheme>.localhost.
  const os = options.os ?? nativeOs()
  const origin = os === 'windows' ? 'http://lmsfile.localhost' : 'lmsfile://localhost'
  const query = new URLSearchParams({ u: source, course: courseId })
  if (options.download) query.set('download', '1')
  if (options.foreground) query.set('foreground', '1')
  return `${origin}/get?${query}`
}

export { previewKind } from '@app/lib/file-types'
/** The notes of course `courseId` in `sections`. */
export const listNotes = (courseId: string, sections: string[]): Promise<LocalFile[]> =>
  invoke('list_course_notes', { courseId, sections })
export const readNote = async (context: CourseFolder, id: string): Promise<LocalFile> => {
  await queues.get(key(context, id))?.catch(() => undefined)
  return invoke('read_course_note', { context, id })
}
/** Runs `write` once the note's earlier writes ended, whether or not they
 * succeeded. */
const queued = async <T>(name: string, write: () => Promise<T>): Promise<T> => {
  const previous = queues.get(name) ?? Promise.resolve()
  const operation = previous.catch(() => undefined).then(write)
  queues.set(name, operation)
  try {
    return await operation
  } finally {
    if (queues.get(name) === operation) queues.delete(name)
  }
}
/** An empty `id` makes a new note. */
export const saveNote = (context: CourseFolder, id: string, text: string) =>
  queued(key(context, id || 'new'), () =>
    invoke<LocalFile>('save_course_note', { context, id, text })
  )
/** Moves a note to the deleted ones, or back with `restore`. */
export const moveNote = (context: CourseFolder, id: string, restore = false) =>
  queued(key(context, id), () =>
    invoke<void>('move_course_note', { context, id, restore })
  )
/**
 * Asks Core what an item or link opens as. A file is read from the course
 * folder; with `download`, Core fetches it first with its signed-in LMS
 * session. Files over `limit` bytes report their size.
 */
export const openMaterial = (
  courseId: string,
  url: string,
  {
    download = false,
    readText = false,
    limit,
  }: { download?: boolean; readText?: boolean; limit?: number } = {}
): Promise<OpenedMaterial> =>
  invoke('open_material', { courseId, url, download, readText, limit })
export const openStoredFile = (path: string, reveal = false): Promise<void> =>
  invoke('open_course_file', { path, reveal })
/** Puts a stored file itself on the system clipboard (macOS, Windows). */
export const copyStoredFile = (path: string): Promise<void> =>
  invoke('copy_course_file', { path })
/** Opens the system share UI for a stored file at `anchor` (macOS, Windows). */
export const shareStoredFile = (
  path: string,
  anchor: { x: number; y: number; width: number; height: number }
): Promise<void> => invoke('share_course_file', { path, anchor })
