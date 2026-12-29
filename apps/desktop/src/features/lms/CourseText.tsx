import { useMemo } from 'react'
import { listsAsFolder } from '@app/lib/file-types'
import { useCoursePage } from './course-page'
import { FolderRow } from './FolderRow'
import { RichContent, type LinkedFolders } from './RichContent'
import { resourceFile } from './use-lms-reader'

interface CourseTextProps {
  html: string
}

/** Teacher HTML of the open course. A link in it that is an LMS ZIP (its own
 * address, or the file of the resource it points at) is that ZIP's folder
 * row, in place of its card. */
export function CourseText({ html }: CourseTextProps) {
  const { course, reader } = useCoursePage()
  const { materialAt, openLink } = reader
  const folders = useMemo<LinkedFolders>(
    () => ({
      of: (url, lmsFile) => {
        const zip = lmsFile ? url : resourceFile(materialAt(url))
        return zip && listsAsFolder(zip) ? zip : undefined
      },
      render: (url, title) => <FolderRow title={title} url={url} archive />,
    }),
    [materialAt]
  )
  return (
    <RichContent html={html} courseId={course.id} openLink={openLink} folders={folders} />
  )
}
