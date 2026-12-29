import { useId, useState } from 'react'
import { useQuery } from '@tanstack/react-query'
import { deviceClient } from '@app/api/device-client'
import type { OpenedMaterial, SchoolWebTarget, Viewer } from '@app/generated/persistence'
import type { MessageKey } from '@app/i18n'
import { openMaterial } from './files'

export type FileView =
  | { state: 'loading' }
  | {
      state: 'ready'
      path: string
      name: string
      /** How the reader shows it (Core's `file_preview`). */
      viewer: Viewer
      text?: string
      page: SchoolWebTarget
    }
  | (Extract<OpenedMaterial, { state: 'failed' }> & { note?: MessageKey })
  | Exclude<OpenedMaterial, { state: 'ready' | 'failed' }>
export type CourseFile = ReturnType<typeof useCourseFile>
/** Shows a school page: the LMS in the reader, another site where it lives. */
export type OpenPage = (page: SchoolWebTarget) => void

/** The LMS page Core named for the item, if any. */
export const pageOf = (view: FileView): SchoolWebTarget | null =>
  'page' in view ? view.page : null

const viewOf = (material: OpenedMaterial, url: string): FileView => {
  if (material.state !== 'ready') return material
  const { path, name, viewer, text } = material.file
  const { page } = material
  return {
    state: 'ready',
    path,
    name: name || url,
    viewer,
    text: text ?? undefined,
    page,
  }
}

interface CourseFileOptions {
  /** Downloads a missing file within the limit at once. */
  download: boolean
  readText?: boolean
}

/**
 * What an item or link opens as, as Core decides (`open_material`), and a
 * file's state on disk. `fetchNow` downloads a file over `limit` bytes too.
 */
export function useCourseFile(
  url: string,
  courseId: string,
  limit: number,
  { download, readText = false }: CourseFileOptions
) {
  // Each preview asks for itself: the file may have changed since the last.
  const preview = useId()
  const [anySize, setAnySize] = useState(false)
  const queryKey = ['course-file', preview, courseId, url, anySize, download, readText]
  const file = useQuery<FileView>(
    {
      queryKey,
      // A changed size limit applies to the next file opened.
      queryFn: () =>
        openMaterial(courseId, url, {
          download: download || anySize,
          readText,
          limit: anySize ? undefined : limit,
        }).then(
          (material) => viewOf(material, url),
          // A command error is not the item's: Core refused the request.
          () => ({ state: 'failed', reason: 'invalid', page: null })
        ),
      // An answer stays while its preview does; only a failure is asked again.
      staleTime: ({ state: { data } }) =>
        data && data.state !== 'failed' ? 'static' : 0,
    },
    deviceClient
  )
  const answer = file.data ?? { state: 'loading' }
  const view: FileView =
    answer.state === 'failed' && file.isFetching ? { state: 'loading' } : answer
  /** The reader could not draw the file Core prepared. */
  const fail = (note: MessageKey) => {
    const page = pageOf(view)
    const failed: FileView = { state: 'failed', reason: 'network', page, note }
    deviceClient.setQueryData(queryKey, failed)
  }
  return {
    url,
    courseId,
    limit,
    view,
    retry: () => void file.refetch(),
    fetchNow: () => setAnySize(true),
    fail,
  }
}
