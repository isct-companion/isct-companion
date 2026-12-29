import { Folder } from 'lucide-react'
import type { MouseEvent } from 'react'
import { Group } from '@mantine/core'
import { notify } from '@app/stores/notifications'
import type { SchoolSite } from '@app/generated/persistence'
import { t } from '@app/i18n'
import { siteName } from '@app/lib/school-sites'
import { popupNativeMenu, type NativeMenuEntry } from '@app/platform/native-menu'
import { GroupNameInput, TabButton, TabSlot } from './SiteTab'
import { isGroup, renameGroup, tabKey, tabSites, type SiteTab } from './site-tabs'
import { moreMenu, siteEntries, tabMenu, tabName } from './tab-menus'
import { MORE, useTabRow } from './use-tab-row'
import styles from './web.module.scss'

const showMenu = (entries: NativeMenuEntry[], below?: Element) =>
  void popupNativeMenu(entries, below).catch(notify.error)

interface SiteTabsProps {
  site: SchoolSite
  choose: (site: SchoolSite) => void
}

/**
 * The school sites as tabs in the window's top row, arranged by the person
 * as a browser's bookmarks bar is: tabs drag into any order, a group drops
 * its sites down, and the right-click menu groups and names them. More holds
 * what they drop on it, and what a narrow window has no room for, less the
 * current site.
 * Every menu is native, because the school page is a native view over any
 * HTML one. The tabs are buttons in a nav, not Mantine's Tabs: a group's tab
 * and More open menus, and none of them has a panel. What fits is worked out
 * here, not by OverflowList, which folds from one end whatever tab is current
 * or dragged, or by Scroller, which hides tabs without naming them. A folded
 * tab stays laid out, unseen, to keep its width known.
 */
export function SiteTabs({ site, choose }: SiteTabsProps) {
  const row = useTabRow(site)
  const { row: tabs, more } = row.layout
  const holdsCurrent = (tab: SiteTab) => tabSites(tab).includes(site)
  const currentPutAway = more.some(holdsCurrent)
  /** A menu's tab with the current site in it names that too: the row always
   * says where the person is. */
  const withCurrent = (name: string, holds: boolean) =>
    holds ? `${name} · ${t(siteName[site])}` : name

  const arrange = (event: MouseEvent, tab: SiteTab) => {
    event.preventDefault()
    showMenu(tabMenu(tab, row))
  }
  const openMore = (event: MouseEvent<HTMLElement>) => {
    event.preventDefault()
    showMenu(moreMenu(row, site, choose), event.currentTarget)
  }
  const rename = (id: string, name?: string) => {
    row.setNaming(undefined)
    if (name) row.setTabs((now) => renameGroup(now, id, name))
  }

  const content = (tab: SiteTab) => {
    if (!isGroup(tab))
      return (
        <TabButton
          label={tabName(tab)}
          current={site === tab}
          onClick={() => choose(tab)}
          onContextMenu={(event) => arrange(event, tab)}
        />
      )
    if (row.naming === tab.id)
      return <GroupNameInput name={tab.name} done={(name) => rename(tab.id, name)} />
    return (
      <TabButton
        label={withCurrent(tab.name, holdsCurrent(tab))}
        current={holdsCurrent(tab)}
        menu
        leftSection={<Folder size={14} aria-hidden />}
        onClick={(event) =>
          showMenu(siteEntries(tab.sites, site, choose), event.currentTarget)
        }
        onContextMenu={(event) => arrange(event, tab)}
      />
    )
  }

  return (
    <Group
      component="nav"
      pos="relative"
      gap="space1"
      wrap="nowrap"
      flex={1}
      miw={0}
      aria-label={t('web.schoolServices')}
      ref={row.rowRef}
    >
      {[...tabs, ...more].map((tab, index) => {
        const key = tabKey(tab)
        return (
          <TabSlot
            key={key}
            tab={key}
            group={isGroup(tab)}
            fixed={row.naming === key}
            folded={!row.isShown(index)}
            dragging={row.dragged === key}
            drop={row.dropOn(key)}
          >
            {content(tab)}
          </TabSlot>
        )
      })}
      <div
        ref={row.moreRef}
        className={styles.webTabSlot}
        data-folded={row.underMore.length || row.dragged ? undefined : ''}
        data-drop={row.dropOn(MORE)}
      >
        <TabButton
          label={withCurrent(t('web.more'), currentPutAway)}
          current={currentPutAway}
          menu
          onClick={openMore}
          onContextMenu={openMore}
        />
      </div>
    </Group>
  )
}
