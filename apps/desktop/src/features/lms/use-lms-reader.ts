import { useCallback, useState } from 'react'
import type { SchoolWebTarget } from '@app/generated/persistence'
import { useOpenPage } from '@app/features/navigation'
import { downloadOnly } from '@app/lib/file-types'
import type { Assignment, Material } from '@app/lib/model'
import { useSharedRecords } from '@app/stores/shared-records'
import { safeUrl } from './content'
import type { OpenedContent } from './reading-state'
import type { OutlineReading, OutlineState } from './use-outline-reading'

/** The LMS file a resource is. A `url` item's `resourceUrl` is a link,
 * whatever its name ends in. */
export const resourceFile = (m?: Material) =>
  m?.module === 'resource' ? m.resourceUrl : undefined

const including = (list: string[], id: string) =>
  list.includes(id) ? list : [...list, id]

export const toggled = (list: string[], id: string) =>
  list.includes(id) ? list.filter((item) => item !== id) : [...list, id]

/** The item whose file card is open over the outline. */
export interface FileMenu {
  url: string
  title: string
  anchor: Element
}

export type LmsReaderState = ReturnType<typeof useLmsReader>

/** Opens what the outline names: in the reader beside it, as a card over it,
 * or in place. `materials` are every course's, since a text may link to
 * another course. */
export function useLmsReader(
  { outline, opened, setOpened, setViewing }: OutlineState,
  { recordPosition, revealAssignment }: OutlineReading,
  materials: Material[]
) {
  const { assignments } = useSharedRecords()
  const { openWeb } = useOpenPage()
  const [fileMenu, setFileMenu] = useState<FileMenu>()
  const [openFolders, setOpenFolders] = useState<string[]>([])
  /** Items Core answered as a ZIP though their address did not say so. */
  const [archiveItems, setArchiveItems] = useState<string[]>([])

  const open = useCallback(
    (content: OpenedContent) => {
      if (outline.current) recordPosition(outline.current)
      setOpened(content)
      setViewing(true)
    },
    [outline, recordPosition, setOpened, setViewing]
  )
  const close = () => {
    if (outline.current) recordPosition(outline.current)
    setOpened(undefined)
    setViewing(false)
  }
  /**
   * Files the app cannot preview open as a popover at the clicked item, so the
   * reading pane is only used for content. Returns false for previewable ones.
   */
  const showFileMenu = (url: string | undefined, title: string, anchor?: Element) => {
    if (!url || !anchor || !downloadOnly(url)) return false
    setFileMenu({ url, title, anchor })
    return true
  }
  const openMaterial = useCallback(
    (m: Material, anchor?: Element) => {
      if (showFileMenu(safeUrl(m.resourceUrl), m.title, anchor)) return
      open({ id: m.id, title: m.title, kind: 'material' })
    },
    [open]
  )
  /**
   * A page in the reader's web view: the LMS, and pages outside the school
   * sites, where a link out of an LMS page lands as well.
   */
  const openWebPage = (url: string, title: string) =>
    open({ id: `official:${url}`, title, kind: 'official', url })
  /**
   * A school page Core named: the LMS in the reader's signed-in view, the
   * syllabus in its frame, any other school site on the Web page (the reader
   * lets the item go, so coming back does not open it there again).
   */
  const openPage = ({ site, url }: SchoolWebTarget, title: string) => {
    if (site === 'science-lms') return openWebPage(url, title)
    if (site === 'syllabus')
      return open({ id: `syllabus:${url}`, title, kind: 'syllabus', url })
    close()
    openWeb(url, 'lectures')
  }
  const openAssignment = useCallback(
    (a: Assignment) => {
      setViewing(false)
      requestAnimationFrame(() => revealAssignment(a.id))
    },
    [setViewing, revealAssignment]
  )
  /** The course item a link points at, by its page or its file. */
  const materialAt = useCallback(
    (url: string) => materials.find((m) => m.url === url || m.resourceUrl === url),
    [materials]
  )
  const openLink = useCallback(
    (url: string, title: string, anchor?: Element) => {
      const material = materialAt(url)
      if (material) return openMaterial(material, anchor)
      const assignment = assignments.find((a) => a.sourceUrl === url)
      if (assignment) return openAssignment(assignment)
      if (showFileMenu(url, title, anchor)) return
      open({ id: `link:${url}`, title, kind: 'link', url })
    },
    [materialAt, assignments, openMaterial, openAssignment, open]
  )
  /**
   * Core answered a ZIP for an item the reader opened: its row becomes a
   * folder and opens, and the reader closes. False for anything without a
   * row (a link), which the reader lists itself.
   */
  const archiveInOutline = ({ id, kind }: OpenedContent) => {
    if (kind !== 'material') return false
    setArchiveItems((list) => including(list, id))
    setOpenFolders((list) => including(list, id))
    close()
    return true
  }
  return {
    opened,
    open,
    close,
    openMaterial,
    openPage,
    openWebPage,
    openLink,
    materialAt,
    archiveInOutline,
    archiveItems,
    openFolders,
    toggleFolder: (id: string) => setOpenFolders((list) => toggled(list, id)),
    fileMenu,
    closeFileMenu: () => setFileMenu(undefined),
  }
}
