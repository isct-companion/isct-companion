import { pointerWithin, type CollisionDetection, type DragMoveEvent } from '@dnd-kit/core'
import type { SchoolSite } from '@app/generated/persistence'
import type { Side } from './site-tabs'

/** The places a tab can be dropped besides the tabs themselves. */
export const MORE = 'more'
export const ROW = 'row'

/** Where a dragged tab would land: beside a tab, or under More. */
export type Drop = { target: SchoolSite; side: Side } | { target: typeof MORE }

/** The tab under the pointer; the row itself only where there is none. */
export const tabUnderPointer: CollisionDetection = (args) => {
  const hits = pointerWithin(args)
  const tabs = hits.filter(({ id }) => id !== ROW)
  return tabs.length ? tabs : hits
}

/** Where the drag is over; past the last tab, that is the row's end. */
export const landingOf = (
  { active, over, activatorEvent, delta }: DragMoveEvent,
  lastTab: SchoolSite | undefined
): Drop | undefined => {
  if (!over || over.id === active.id) return undefined
  if (over.id === MORE) return { target: MORE }
  if (over.id === ROW)
    return lastTab && lastTab !== active.id
      ? { target: lastTab, side: 'after' }
      : undefined

  const x = (activatorEvent as PointerEvent).clientX + delta.x
  const middle = over.rect.left + over.rect.width / 2
  return { target: over.id as SchoolSite, side: x < middle ? 'before' : 'after' }
}
