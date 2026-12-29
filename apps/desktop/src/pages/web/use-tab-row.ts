import {
  MeasuringStrategy,
  PointerSensor,
  useSensor,
  useSensors,
  type DndContextProps,
  type DragMoveEvent,
} from '@dnd-kit/core'
import { useLayoutEffect, useRef, useState, type RefObject } from 'react'
import { shallowEqual, useLocalStorage } from '@mantine/hooks'
import type { SchoolSite } from '@app/generated/persistence'
import {
  defaultLayout,
  lastVisiblePlace,
  placeTab,
  putUnderMore,
  readTabs,
  removeTab,
  showInRow,
  tabsThatFit,
  type TabLayout,
  type TabRowSizes,
} from './site-tabs'
import { landingOf, MORE, tabUnderPointer, type Drop } from './tab-drag'

/** View state of this device, never synced, like the page's zoom. */
const LAYOUT = 'isct-companion-school-site-tabs'
const DEFAULT = defaultLayout()
/** A press that moves this far, in px, drags; a shorter one is a click. */
const DRAG_DISTANCE = 5
/** More comes into the row with a drag, which moves the places in it. */
const MEASURING = { droppable: { strategy: MeasuringStrategy.Always } }

/** The row's widths, measured again when it, a tab, the text size or the
 * language changes. Mantine's `useResizeObserver` follows one element and
 * answers a frame late; this one follows every tab, before the row is drawn. */
function useRowSizes(
  row: RefObject<HTMLElement | null>,
  layout: TabLayout,
  visiting: boolean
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
  }, [row, layout, visiting])
  return sizes
}

/** The person's arrangement of the tabs on this device, what of it fits the
 * window, and dragging a tab to another place or under More. */
export function useTabRow(site: SchoolSite, choose: (site: SchoolSite) => void) {
  // No `defaultValue`: Mantine would store it, and the row would no longer
  // follow this version's order.
  const [saved, setSaved] = useLocalStorage<TabLayout>({
    key: LAYOUT,
    deserialize: readTabs,
    getInitialValueInEffect: false,
  })
  /** The tab being dragged; More shows meanwhile, to drop it on. */
  const [dragged, setDragged] = useState<SchoolSite>()
  const [drop, setDrop] = useState<Drop>()
  const rowRef = useRef<HTMLDivElement>(null)
  const layout = saved ?? DEFAULT
  const { more } = layout
  // A removed site a link opened has a tab for as long as it is open.
  const visiting = layout.removed.includes(site)
  const tabs = visiting ? [...layout.row, site] : layout.row
  const sizes = useRowSizes(rowRef, layout, visiting)

  /** The tabs that stay in the row whatever its room, by index. */
  const keptIn = (list: readonly SchoolSite[]) =>
    list.flatMap((tab, index) => (tab === site || tab === dragged ? [index] : []))
  const shown = sizes
    ? tabsThatFit(
        { ...sizes, tabs: sizes.tabs.slice(0, tabs.length) },
        keptIn(tabs),
        more.length > 0 || Boolean(dragged)
      )
    : tabs.map((_, index) => index)

  const setLayout = (change: (now: TabLayout) => TabLayout) =>
    setSaved((now) => change(now ?? DEFAULT))
  /** To the last place in the row that is on screen, so it does not go back
   * under More at once. */
  const bringBack = (tab: SchoolSite) => {
    const all = [...tabs, ...more]
    const others = tabs.filter((entry) => entry !== tab)
    const widthOf = (entry: SchoolSite) => sizes?.tabs[all.indexOf(entry)] ?? 0
    const at = sizes
      ? lastVisiblePlace(
          { ...sizes, tabs: others.map(widthOf) },
          widthOf(tab),
          keptIn(others),
          more.some((entry) => entry !== tab)
        )
      : others.length
    setLayout((now) => showInRow(now, tab, at))
  }
  /** Removing the open site opens the first one left. */
  const remove = (tab: SchoolSite) => {
    setLayout((now) => removeTab(now, tab))
    const next = [...tabs, ...more].find((entry) => entry !== tab)
    if (tab === site && next) choose(next)
  }

  const land = (moved: SchoolSite, to: Drop) =>
    setLayout((now) =>
      to.target === MORE
        ? putUnderMore(now, moved)
        : placeTab(now, moved, to.side, to.target)
    )
  const landing = (event: DragMoveEvent) => landingOf(event, tabs[shown.at(-1) ?? -1])
  const endDrag = () => {
    setDragged(undefined)
    setDrop(undefined)
  }
  const sensors = useSensors(
    useSensor(PointerSensor, { activationConstraint: { distance: DRAG_DISTANCE } })
  )
  const drag: DndContextProps = {
    sensors,
    measuring: MEASURING,
    collisionDetection: tabUnderPointer,
    onDragStart: ({ active }) => setDragged(active.id as SchoolSite),
    onDragMove: (event) => {
      const next = landing(event)
      setDrop((now) => (shallowEqual(now, next) ? now : next))
    },
    onDragEnd: (event) => {
      endDrag()
      const to = landing(event)
      if (to) land(event.active.id as SchoolSite, to)
    },
    onDragCancel: endDrag,
  }

  return {
    rowRef,
    /** What the row's `DndContext` takes. */
    drag,
    layout,
    tabs,
    more,
    setLayout,
    /** Whether the tab at this place of the row, then More, is on screen. */
    isShown: (index: number) => shown.includes(index),
    /** What had no room, then what the person put away. */
    underMore: [...tabs.filter((_, index) => !shown.includes(index)), ...more],
    bringBack,
    remove: tabs.length + more.length > 1 ? remove : undefined,
    dragged,
    /** How the dragged tab would land on `place`, when it is over it. */
    dropOn: (place: SchoolSite | typeof MORE) => {
      if (drop?.target !== place) return undefined
      return 'side' in drop ? drop.side : 'into'
    },
  }
}

export type TabRow = ReturnType<typeof useTabRow>
