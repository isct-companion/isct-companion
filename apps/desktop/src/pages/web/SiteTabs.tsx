import { DndContext, DragOverlay, useDroppable } from '@dnd-kit/core'
import type { MouseEvent, ReactNode, Ref } from 'react'
import { Group } from '@mantine/core'
import { useMergedRef } from '@mantine/hooks'
import { notify } from '@app/stores/notifications'
import type { SchoolSite } from '@app/generated/persistence'
import { t } from '@app/i18n'
import { siteName } from '@app/lib/school-sites'
import { popupNativeMenu, type NativeMenuEntry } from '@app/platform/native-menu'
import { TabButton, TabSlot } from './SiteTab'
import { MORE, ROW } from './tab-drag'
import { moreMenu, tabMenu } from './tab-menus'
import { useTabRow } from './use-tab-row'
import styles from './web.module.scss'

const showMenu = (entries: NativeMenuEntry[], below?: Element) =>
  void popupNativeMenu(entries, below).catch(notify.error)

interface SiteTabsProps {
  site: SchoolSite
  choose: (site: SchoolSite) => void
}

/**
 * The school sites as tabs in the window's top row: they drag into any order,
 * and the right-click menu puts one under More or removes it. More holds what
 * they drop on it, and what a narrow window has no room for, less the current
 * site.
 * Every menu is native, because the school page is a native view over any
 * HTML one. The tabs are buttons in a nav, not Mantine's Tabs: More opens a
 * menu, and none of them has a panel. What fits is worked out here, not by
 * OverflowList, which folds from one end whatever tab is current or dragged, or
 * by Scroller, which hides tabs without naming them. A folded tab stays laid
 * out, unseen, to keep its width known.
 */
export function SiteTabs({ site, choose }: SiteTabsProps) {
  const row = useTabRow(site, choose)
  const { tabs, more, dragged } = row
  const putAway = more.includes(site)
  // The row always says where the person is.
  const moreName = putAway ? `${t('web.more')} · ${t(siteName[site])}` : t('web.more')

  const arrange = (event: MouseEvent, tab: SchoolSite) => {
    event.preventDefault()
    showMenu(tabMenu(tab, row))
  }
  const openMore = (event: MouseEvent<HTMLElement>) => {
    event.preventDefault()
    showMenu(moreMenu(row, site, choose), event.currentTarget)
  }

  return (
    <DndContext {...row.drag}>
      <Row rowRef={row.rowRef}>
        {[...tabs, ...more].map((tab, index) => (
          <TabSlot
            key={tab}
            site={tab}
            folded={!row.isShown(index)}
            dragging={dragged === tab}
            drop={row.dropOn(tab)}
          >
            <TabButton
              label={t(siteName[tab])}
              current={site === tab}
              onClick={() => choose(tab)}
              onContextMenu={(event) => arrange(event, tab)}
            />
          </TabSlot>
        ))}
        <MoreSlot
          folded={!row.underMore.length && !dragged}
          over={Boolean(row.dropOn(MORE))}
        >
          <TabButton
            label={moreName}
            current={putAway}
            menu
            onClick={openMore}
            onContextMenu={openMore}
          />
        </MoreSlot>
      </Row>
      {/* The tab in hand, under the pointer. */}
      <DragOverlay dropAnimation={null}>
        {dragged && <TabButton label={t(siteName[dragged])} current />}
      </DragOverlay>
    </DndContext>
  )
}

interface RowProps {
  rowRef: Ref<HTMLDivElement>
  children: ReactNode
}

/** The row, whose free end takes a tab too. */
function Row({ rowRef, children }: RowProps) {
  const { setNodeRef } = useDroppable({ id: ROW })
  return (
    <Group
      component="nav"
      pos="relative"
      gap="space1"
      wrap="nowrap"
      flex={1}
      miw={0}
      aria-label={t('web.schoolServices')}
      ref={useMergedRef(rowRef, setNodeRef)}
    >
      {children}
    </Group>
  )
}

interface MoreSlotProps {
  folded: boolean
  /** A dragged tab is over it. */
  over: boolean
  children: ReactNode
}

/** More's place, there while it holds something or a tab may be dropped on it. */
function MoreSlot({ folded, over, children }: MoreSlotProps) {
  const { setNodeRef } = useDroppable({ id: MORE, disabled: folded })
  return (
    <div
      ref={setNodeRef}
      className={styles.webTabSlot}
      data-folded={folded ? '' : undefined}
      data-drop={over ? 'into' : undefined}
    >
      {children}
    </div>
  )
}
