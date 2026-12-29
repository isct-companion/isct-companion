import { combine } from '@atlaskit/pragmatic-drag-and-drop/combine'
import {
  dropTargetForElements,
  monitorForElements,
} from '@atlaskit/pragmatic-drag-and-drop/element/adapter'
import {
  extractInstruction,
  type Operation,
} from '@atlaskit/pragmatic-drag-and-drop-hitbox/list-item'
import {
  useEffect,
  useEffectEvent,
  useLayoutEffect,
  useRef,
  useState,
  type RefObject,
} from 'react'
import { useLocalStorage } from '@mantine/hooks'
import type { SchoolSite } from '@app/generated/persistence'
import {
  defaultLayout,
  lastVisiblePlace,
  placeTab,
  putUnderMore,
  readTabs,
  showInRow,
  tabKey,
  tabSites,
  tabsThatFit,
  type SiteTab,
  type TabLayout,
  type TabRowSizes,
} from './site-tabs'

/** View state of this device, never synced, like the page's zoom. */
const LAYOUT = 'isct-companion-school-site-tabs'
const DEFAULT = defaultLayout()
/** The More button among the places a tab can be dropped. */
export const MORE = 'more'

/** Where the dragged tab would land now. */
type Drop = { target: string; placement: Operation }

/** The row's widths, measured again when it, a tab, the text size or the
 * language changes. Mantine's `useResizeObserver` follows one element and
 * answers a frame late; this one follows every tab, before the row is drawn. */
function useRowSizes(
  row: RefObject<HTMLElement | null>,
  layout: TabLayout,
  naming: string | undefined
) {
  const [sizes, setSizes] = useState<TabRowSizes>()
  useLayoutEffect(() => {
    const element = row.current
    if (!element) return
    const slots = [...element.children]
    const measure = () => {
      // A kept page that is not shown has no width to fit into.
      if (!element.clientWidth) return
      const widths = slots.map((slot) => slot.getBoundingClientRect().width)
      setSizes({
        room: element.clientWidth,
        tabs: widths.slice(0, -1),
        more: widths.at(-1) ?? 0,
        gap: parseFloat(getComputedStyle(element).columnGap) || 0,
      })
    }
    measure()
    const observer = new ResizeObserver(measure)
    for (const target of [element, ...slots]) observer.observe(target)
    return () => observer.disconnect()
  }, [row, layout, naming])
  return sizes
}

/** The person's arrangement of the tabs on this device, what of it fits the
 * window, and dragging a tab to another place or under More. */
export function useTabRow(site: SchoolSite) {
  // No `defaultValue`: Mantine would store it, and the row would no longer
  // follow this version's order.
  const [saved, setSaved] = useLocalStorage<TabLayout>({
    key: LAYOUT,
    deserialize: readTabs,
    getInitialValueInEffect: false,
  })
  /** The group whose name is being typed. */
  const [naming, setNaming] = useState<string>()
  /** The tab being dragged; More shows meanwhile, to drop it on. */
  const [dragged, setDragged] = useState<string>()
  const [drop, setDrop] = useState<Drop>()
  const rowRef = useRef<HTMLDivElement>(null)
  const moreRef = useRef<HTMLDivElement>(null)
  const layout = saved ?? DEFAULT
  const { row: tabs, more } = layout
  const sizes = useRowSizes(rowRef, layout, naming)

  /** The tabs that stay in the row whatever its room, by index. */
  const keptIn = (list: readonly SiteTab[]) =>
    list.flatMap((tab, index) =>
      tabSites(tab).includes(site) || [naming, dragged].includes(tabKey(tab))
        ? [index]
        : []
    )
  const shown = sizes
    ? tabsThatFit(
        { ...sizes, tabs: sizes.tabs.slice(0, tabs.length) },
        keptIn(tabs),
        more.length > 0 || Boolean(dragged)
      )
    : tabs.map((_, index) => index)

  const setLayout = (change: (now: TabLayout) => TabLayout) =>
    setSaved((now) => change(now ?? DEFAULT))
  const setTabs = (change: (now: SiteTab[]) => SiteTab[]) =>
    setLayout((now) => ({ ...now, row: change(now.row) }))
  /** To the last place in the row that is on screen, so it does not go back
   * under More at once. */
  const bringBack = (tab: SiteTab) => {
    const key = tabKey(tab)
    const all = [...tabs, ...more]
    const others = tabs.filter((entry) => tabKey(entry) !== key)
    const widthOf = (entry: SiteTab) => sizes?.tabs[all.indexOf(entry)] ?? 0
    const at = sizes
      ? lastVisiblePlace(
          { ...sizes, tabs: others.map(widthOf) },
          widthOf(tab),
          keptIn(others),
          more.some((entry) => tabKey(entry) !== key)
        )
      : others.length
    setLayout((now) => showInRow(now, key, at))
  }

  /** The innermost target under the pointer; past the last tab, its end. */
  const landing = useEffectEvent(
    (
      moved: unknown,
      targets: { data: Record<string | symbol, unknown> }[]
    ): Drop | undefined => {
      const over = targets[0]
      if (!over) return undefined
      const last = tabs[shown.at(-1) ?? -1]
      const target = over.data.tab ?? (last && tabKey(last))
      if (typeof target !== 'string' || target === moved) return undefined
      if (target === MORE) return { target, placement: 'combine' }
      const placement = extractInstruction(over.data)?.operation ?? 'reorder-after'
      return { target, placement }
    }
  )
  const land = useEffectEvent((moved: string, { target, placement }: Drop) => {
    if (target === MORE) setLayout((now) => putUnderMore(now, moved))
    else setTabs((now) => placeTab(now, moved, placement, target))
  })
  useEffect(() => {
    const element = rowRef.current
    const moreSlot = moreRef.current
    if (!element || !moreSlot) return
    return combine(
      dropTargetForElements({ element }),
      dropTargetForElements({ element: moreSlot, getData: () => ({ tab: MORE }) }),
      monitorForElements({
        canMonitor: ({ source }) => element.contains(source.element),
        onDragStart: ({ source }) => setDragged(String(source.data.tab)),
        onDrag: ({ source, location }) => {
          const next = landing(source.data.tab, location.current.dropTargets)
          setDrop((now) =>
            now?.target === next?.target && now?.placement === next?.placement
              ? now
              : next
          )
        },
        onDrop: ({ source, location }) => {
          setDragged(undefined)
          setDrop(undefined)
          const moved = source.data.tab
          const to = landing(moved, location.current.dropTargets)
          if (to && typeof moved === 'string') land(moved, to)
        },
      })
    )
  }, [])

  return {
    rowRef,
    moreRef,
    layout,
    setLayout,
    setTabs,
    /** Whether the tab at this place of the row, then More, is on screen. */
    isShown: (index: number) => shown.includes(index),
    /** What had no room, then what the person put away. */
    underMore: [...tabs.filter((_, index) => !shown.includes(index)), ...more],
    bringBack,
    naming,
    setNaming,
    dragged,
    /** How the dragged tab would land on `key`, when it is over it. */
    dropOn: (key: string) => (drop?.target === key ? drop.placement : undefined),
  }
}

export type TabRow = ReturnType<typeof useTabRow>
