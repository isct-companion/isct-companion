import { NavLink } from '@mantine/core'
import { extension, fileFamily } from '@app/lib/file-types'
import { FileTile } from './LmsIcon'

export const megabytes = (bytes: number) =>
  `${Math.max(0.1, bytes / 1024 / 1024).toFixed(bytes < 10 * 1024 * 1024 ? 1 : 0)} MB`
/** A file's size in the unit that reads best. */
export const fileSize = (bytes: number) =>
  bytes < 1024 * 1024 ? `${Math.max(1, Math.round(bytes / 1024))} KB` : megabytes(bytes)

/** A path inside a ZIP or a folder's file name, as a URL `file-types` reads. */
export const byName = (name: string) => `https://file.invalid/${encodeURIComponent(name)}`

interface FileRowProps {
  name: string
  bytes?: number
  onOpen: (row: HTMLElement) => void
}

/**
 * A file listed in a folder or a ZIP: its name over its folder inside the
 * ZIP, its type and size. Names carry the extension; folder URLs may not.
 */
export function FileRow({ name, bytes, onOpen }: FileRowProps) {
  const slash = name.lastIndexOf('/')
  return (
    <NavLink
      component="button"
      type="button"
      data-file-row
      title={name}
      label={name.slice(slash + 1)}
      description={[
        slash > 0 && name.slice(0, slash),
        extension(byName(name)).toUpperCase(),
        bytes !== undefined && fileSize(bytes),
      ]
        .filter(Boolean)
        .join(' · ')}
      leftSection={<FileTile family={fileFamily(byName(name))} />}
      onClick={(event) => onOpen(event.currentTarget)}
    />
  )
}
