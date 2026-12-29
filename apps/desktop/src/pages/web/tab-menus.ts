import type { SchoolSite } from '@app/generated/persistence'
import { t } from '@app/i18n'
import { siteName } from '@app/lib/school-sites'
import type { NativeMenuEntry } from '@app/platform/native-menu'
import { defaultLayout, isDefaultLayout, putUnderMore } from './site-tabs'
import type { TabRow } from './use-tab-row'

const action = (text: string, run: () => void): NativeMenuEntry => ({
  kind: 'action',
  text,
  run,
})

const restoring = ({ layout, setLayout }: TabRow): NativeMenuEntry[] =>
  isDefaultLayout(layout)
    ? []
    : [
        { kind: 'separator' },
        action(t('web.tabs.restoreDefault'), () => setLayout(defaultLayout)),
      ]

/** A tab's right-click menu: what a drag does not do. */
export const tabMenu = (tab: SchoolSite, row: TabRow): NativeMenuEntry[] => {
  const { remove, setLayout } = row
  return [
    action(t('web.tabs.moveToMore'), () => setLayout((now) => putUnderMore(now, tab))),
    ...(remove ? [action(t('common.remove'), () => remove(tab))] : []),
    ...restoring(row),
  ]
}

/** The tabs under More. A native menu gives nothing to drag, so the way back
 * to the row is an entry in it. */
export const moreMenu = (
  row: TabRow,
  current: SchoolSite,
  choose: (site: SchoolSite) => void
): NativeMenuEntry[] => [
  ...row.underMore.map((site): NativeMenuEntry => ({
    kind: 'action',
    text: t(siteName[site]),
    checked: site === current,
    run: () => choose(site),
  })),
  { kind: 'separator' },
  {
    kind: 'menu',
    text: t('web.tabs.showInRow'),
    entries: row.underMore.map((site) =>
      action(t(siteName[site]), () => row.bringBack(site))
    ),
  },
  ...restoring(row),
]
