import type { SchoolSite } from '@app/generated/persistence'

/** The row in order, what the person put away under More, and what they took
 * off both. */
export type TabLayout = Record<'row' | 'more' | 'removed', SchoolSite[]>
/** The side of another tab a dropped one lands on. */
export type Side = 'before' | 'after'

/** The row before anyone arranges it: the sites students open most first. */
export const defaultTabs: readonly SchoolSite[] = [
  'science-lms',
  'kyomu',
  'science-portal',
  'tokyo-portal',
  'tokyo-mail',
  'syllabus',
  'study-guide',
  'library',
  'tsubame',
]

export const defaultLayout = (): TabLayout => ({
  row: [...defaultTabs],
  more: [],
  removed: [],
})
export const isDefaultLayout = ({ row, more, removed }: TabLayout) =>
  !more.length &&
  !removed.length &&
  row.every((site, index) => site === defaultTabs[index])

/**
 * The saved layout, repaired so every site has exactly one place: a site this
 * version dropped or that is listed twice goes, one it added joins the row's
 * end, and anything unreadable is the default.
 */
export const readTabs = (saved = ''): TabLayout => {
  let stored: Partial<Record<keyof TabLayout, unknown>> = {}
  try {
    stored = (JSON.parse(saved) ?? {}) as typeof stored
  } catch {
    // The default.
  }
  const missing = new Set<unknown>(defaultTabs)
  const take = (value: unknown): value is SchoolSite => missing.delete(value)
  const read = (list: unknown) => (Array.isArray(list) ? list.filter(take) : [])
  const row = read(stored.row)
  const more = read(stored.more)
  const removed = read(stored.removed)
  return {
    row: [...row, ...defaultTabs.filter((site) => missing.has(site))],
    more,
    removed,
  }
}

/** The layout without the site, wherever it was. */
const without = (layout: TabLayout, site: SchoolSite): TabLayout => {
  const others = (list: SchoolSite[]) => list.filter((entry) => entry !== site)
  return {
    row: others(layout.row),
    more: others(layout.more),
    removed: others(layout.removed),
  }
}

/** Puts a site away under More, after what is there. */
export const putUnderMore = (layout: TabLayout, site: SchoolSite): TabLayout => {
  const rest = without(layout, site)
  return { ...rest, more: [...rest.more, site] }
}

/** Takes a site off the row and More; the default layout brings it back. */
export const removeTab = (layout: TabLayout, site: SchoolSite): TabLayout => {
  const rest = without(layout, site)
  return { ...rest, removed: [...rest.removed, site] }
}

/** Brings a site to a place in the row, wherever it was. */
export const showInRow = (layout: TabLayout, site: SchoolSite, at: number): TabLayout => {
  const rest = without(layout, site)
  return { ...rest, row: rest.row.toSpliced(at, 0, site) }
}

/** Moves a site next to another in the row; past the last without one. */
export const placeTab = (
  layout: TabLayout,
  site: SchoolSite,
  side: Side,
  target: SchoolSite
): TabLayout => {
  if (site === target) return layout
  const { row } = without(layout, site)
  const beside = row.indexOf(target)
  const at = beside < 0 ? row.length : beside + (side === 'before' ? 0 : 1)
  return showInRow(layout, site, at)
}

/** What the tab row measures: its own width, each tab's, the More button's
 * and the gap between them, in px. */
export type TabRowSizes = {
  room: number
  tabs: readonly number[]
  more: number
  gap: number
}

/**
 * The tabs the row has room for, by index and in order; the others go in its
 * More menu. The `kept` ones (the current site, a tab being dragged) stay
 * whatever the room, and a shorter tab never jumps ahead of one that did not
 * fit. `always` is a More button that shows whatever the room.
 */
export const tabsThatFit = (
  { room, tabs, more, gap }: TabRowSizes,
  kept: readonly number[],
  always = false
): number[] => {
  const all = tabs.map((_, index) => index)
  const whole = tabs.reduce((sum, width) => sum + width + gap, -gap)
  if (!always && whole <= room) return all
  let left = kept.reduce((rest, index) => rest - (tabs[index] ?? 0) - gap, room - more)
  let full = false
  return all.filter((index) => {
    if (kept.includes(index)) return true
    left -= (tabs[index] ?? 0) + gap
    full ||= left < 0
    return !full
  })
}

/** The last place in the row where one more tab of this width is on screen. */
export const lastVisiblePlace = (
  sizes: TabRowSizes,
  width: number,
  kept: readonly number[],
  always: boolean
): number => {
  const shows = (at: number) =>
    tabsThatFit(
      { ...sizes, tabs: sizes.tabs.toSpliced(at, 0, width) },
      kept.map((index) => (index < at ? index : index + 1)),
      always
    ).includes(at)
  let at = sizes.tabs.length
  while (at > 0 && !shows(at)) at--
  return at
}
