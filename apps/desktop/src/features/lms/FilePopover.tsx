import { useEffect, useLayoutEffect, type Ref } from 'react'
import { Popover, Stack } from '@mantine/core'
import { assignRef } from '@mantine/hooks'
import { ExternalLink } from '@app/components/ExternalLink'
import type { SchoolWebTarget } from '@app/generated/persistence'
import { t } from '@app/i18n'
import { downloadLimit } from '@app/lib/course-file-policy'
import { useSettings } from '@app/stores/settings'
import { useCourseFile } from './course-file'
import { useCoursePage } from './course-page'
import { CardHead, FileCard } from './FileCard'
import type { FileMenu } from './use-lms-reader'

interface AnchorProps {
  element: Element
  ref?: Ref<Element>
}

/** Hands the popover an element already on the page as its target. */
function Anchor({ element, ref }: AnchorProps) {
  useLayoutEffect(() => {
    assignRef(ref, element)
    return () => void assignRef(ref, null)
  }, [element, ref])
  return null
}

/**
 * Files the app cannot preview stay in the outline: their card opens as a
 * popover at the clicked item instead of taking over the reading pane.
 */
export function FilePopover({ url, title, anchor }: FileMenu) {
  const { course, reader } = useCoursePage()
  const limit = downloadLimit(useSettings())
  const file = useCourseFile(url, course.id, limit, { download: false })
  const { view } = file
  const openPage = (page: SchoolWebTarget) => {
    reader.closeFileMenu()
    reader.openPage(page, title)
  }
  // A school page opens where it belongs, as from the reader.
  useEffect(() => {
    if (view.state === 'page') openPage(view)
    // It runs once per answer.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [view])
  return (
    <Popover
      opened
      onChange={(opened) => !opened && reader.closeFileMenu()}
      width={360}
      position="bottom-start"
      withRoles={false}
      trapFocus
    >
      <Popover.Target>
        <Anchor element={anchor} />
      </Popover.Target>
      <Popover.Dropdown p="spaceCard" role="dialog" aria-label={title}>
        {view.state === 'external' ? (
          // A page outside the school sites, for the system browser.
          <Stack gap="space6">
            <CardHead family="link" title={title} />
            <ExternalLink href={view.url}>{t('common.openInBrowser')}</ExternalLink>
          </Stack>
        ) : (
          <FileCard course={file} title={title} openPage={openPage} previewable={false} />
        )}
      </Popover.Dropdown>
    </Popover>
  )
}
