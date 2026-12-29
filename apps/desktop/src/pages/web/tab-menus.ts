import type { SchoolSite } from '@app/generated/persistence'
import { t } from '@app/i18n'
import { siteName } from '@app/lib/school-sites'
import type { NativeMenuEntry } from '@app/platform/native-menu'
import {
  defaultLayout,
  groupTab,
  isDefaultLayout,
  isGroup,
  placeTab,
  putUnderMore,
  tabKey,
  takeOut,
  ungroup,
  type SiteTab,
} from './site-tabs'
import type { TabRow } from './use-tab-row'

const action = (text: string, run: () => void): NativeMenuEntry => ({
  kind: 'action',
  text,
  run,
})

export const tabName = (tab: SiteTab) => (isGroup(tab) ? tab.name : t(siteName[tab]))

/** The sites a group's tab drops down. */
export const siteEntries = (
  sites: readonly SchoolSite[],
  current: SchoolSite,
  choose: (site: SchoolSite) => void
) =>
  sites.map((site): NativeMenuEntry => ({
    kind: 'action',
    text: t(siteName[site]),
    checked: site === current,
    run: () => choose(site),
  }))

const restoring = ({ layout, setLayout }: TabRow): NativeMenuEntry[] =>
  isDefaultLayout(layout)
    ? []
    : [action(t('web.tabs.restoreDefault'), () => setLayout(defaultLayout))]

const grouping = (tab: SiteTab, { layout, setTabs, setNaming }: TabRow) => {
  if (isGroup(tab))
    return [
      action(t('web.tabs.rename'), () => setNaming(tab.id)),
      {
        kind: 'menu',
        text: t('web.tabs.takeOut'),
        entries: tab.sites.map((site) =>
          action(t(siteName[site]), () => setTabs((now) => takeOut(now, site)))
        ),
      },
      action(t('web.tabs.ungroup'), () => setTabs((now) => ungroup(now, tab.id))),
    ] satisfies NativeMenuEntry[]
  const newGroup = action(t('web.tabs.newGroup'), () => {
    const id = crypto.randomUUID()
    const name = t('web.tabs.newGroupName')
    setTabs((now) => groupTab(now, tab, { id, name }))
    setNaming(id)
  })
  const groups = layout.row.filter(isGroup)
  if (!groups.length) return [newGroup]
  return [
    newGroup,
    {
      kind: 'menu',
      text: t('web.tabs.moveToGroup'),
      entries: groups.map((group) =>
        action(group.name, () =>
          setTabs((now) => placeTab(now, tab, 'combine', group.id))
        )
      ),
    },
  ] satisfies NativeMenuEntry[]
}

const moving = (tab: SiteTab, { layout, setLayout, setTabs }: TabRow) => {
  const key = tabKey(tab)
  const index = layout.row.indexOf(tab)
  const before = layout.row[index - 1]
  const after = layout.row[index + 1]
  const entries: NativeMenuEntry[] = []
  if (before)
    entries.push(
      action(t('web.tabs.moveLeft'), () =>
        setTabs((now) => placeTab(now, key, 'reorder-before', tabKey(before)))
      )
    )
  if (after)
    entries.push(
      action(t('web.tabs.moveRight'), () =>
        setTabs((now) => placeTab(now, key, 'reorder-after', tabKey(after)))
      )
    )
  entries.push(
    action(t('web.tabs.moveToMore'), () => setLayout((now) => putUnderMore(now, key)))
  )
  return entries
}

/** A tab's right-click menu: groups and names it, and moves it. */
export const tabMenu = (tab: SiteTab, row: TabRow): NativeMenuEntry[] =>
  [grouping(tab, row), moving(tab, row), restoring(row)]
    .filter((section) => section.length > 0)
    .flatMap((section, at): NativeMenuEntry[] =>
      at > 0 ? [{ kind: 'separator' }, ...section] : section
    )

/** The tabs under More. A native menu gives nothing to drag, so the way back
 * to the row is an entry in it. */
export const moreMenu = (
  row: TabRow,
  current: SchoolSite,
  choose: (site: SchoolSite) => void
): NativeMenuEntry[] => [
  ...row.underMore.flatMap((tab): NativeMenuEntry[] =>
    isGroup(tab)
      ? [
          {
            kind: 'menu',
            text: tab.name,
            entries: siteEntries(tab.sites, current, choose),
          },
        ]
      : siteEntries([tab], current, choose)
  ),
  { kind: 'separator' },
  {
    kind: 'menu',
    text: t('web.tabs.showInRow'),
    entries: row.underMore.map((tab) => action(tabName(tab), () => row.bringBack(tab))),
  },
  ...restoring(row),
]
