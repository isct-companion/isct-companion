import { useEffect, useLayoutEffect, useRef, useState, type RefObject } from 'react'
import { anchorAt, restoreAnchor, visibleCentre, type ZoomAnchor } from './zoom-anchor'
import { listenForZoom } from './zoom-gesture'

export const MIN_ZOOM = 0.5
export const MAX_ZOOM = 3
const clamp = (value: number) => Math.max(MIN_ZOOM, Math.min(MAX_ZOOM, value))

/** The page at client height `y`, or the nearest one. */
const pageAt = (viewport: HTMLElement, y: number) => {
  let best: HTMLElement | undefined
  let gap = Infinity
  for (const page of viewport.querySelectorAll<HTMLElement>('[data-pdf-page]')) {
    const box = page.getBoundingClientRect()
    const distance = Math.max(box.top - y, y - box.bottom, 0)
    if (distance < gap) {
      gap = distance
      best = page
    }
    if (box.top > y) break
  }
  return best
}

const pagesIn = (viewport: HTMLElement) =>
  viewport.querySelector<HTMLElement>('[data-pdf-pages]')
/** Takes off the transform a pinch is previewed with. */
const dropPreview = (viewport: HTMLElement) => {
  const surface = pagesIn(viewport)
  if (!surface) return
  surface.style.transform = ''
  surface.style.transformOrigin = ''
}

/** The zoom of the pages in `host`, by its tools, a pinch or Ctrl-wheel. */
export function usePdfZoom(host: RefObject<HTMLDivElement | null>) {
  const [zoom, setZoom] = useState(1)
  const zoomValue = useRef(1)
  zoomValue.current = zoom
  // The spot a zoom keeps in place, applied once the new size is laid out.
  const anchor = useRef<ZoomAnchor | undefined>(undefined)
  /** Zoom from the toolbar, around the middle of what is shown. */
  const zoomTo = (value: number) => {
    const next = clamp(value)
    const viewport = host.current
    if (!viewport || next === zoomValue.current) return
    const centre = visibleCentre(viewport)
    const page = pageAt(viewport, centre.y)
    if (page) anchor.current = anchorAt(page, centre.x, centre.y)
    setZoom(next)
  }
  // Before paint: drop the pinch preview's transform and scroll the anchored
  // spot back under the pointer, so a zoom never jumps.
  useLayoutEffect(() => {
    if (host.current) dropPreview(host.current)
    const point = anchor.current
    anchor.current = undefined
    if (point) restoreAnchor(point)
  }, [host, zoom])
  useEffect(() => {
    const viewport = host.current
    if (!viewport) return
    let base = zoomValue.current
    let pending = base
    let gesturing = false
    let timer: ReturnType<typeof setTimeout> | undefined
    let touchDistance = 0
    // Where the pointer was at the last gesture step.
    let pointerX = 0
    let pointerY = 0
    const commit = () => {
      clearTimeout(timer)
      timer = undefined
      if (pending === zoomValue.current) {
        dropPreview(viewport)
      } else {
        // Measured with the preview transform still on, so the spot the
        // person sees under the pointer is the one kept there; the layout
        // effect removes the transform and scrolls.
        const page = pageAt(viewport, pointerY)
        if (page) anchor.current = anchorAt(page, pointerX, pointerY)
        zoomValue.current = pending
        setZoom(pending)
      }
      base = pending
    }
    const preview = (value: number, x: number, y: number) => {
      pointerX = x
      pointerY = y
      pending = clamp(value)
      const surface = pagesIn(viewport)
      if (surface) {
        if (!surface.style.transform) {
          const bounds = surface.getBoundingClientRect()
          surface.style.transformOrigin = `${x - bounds.left}px ${y - bounds.top}px`
        }
        surface.style.transform = `scale(${pending / base})`
      }
      clearTimeout(timer)
      timer = setTimeout(commit, 140)
    }
    const stopZoom = listenForZoom(viewport, {
      start: () => {
        gesturing = true
        base = zoomValue.current
        clearTimeout(timer)
      },
      pinch: (scale, x, y) => {
        preview(base * scale, x, y)
        // Keep the original gesture scale until its end; no canvas redraw per frame.
        clearTimeout(timer)
      },
      end: () => {
        gesturing = false
        commit()
      },
      wheel: (factor, x, y) => {
        if (gesturing) return
        // A new wheel gesture starts from the zoom shown now, which the zoom
        // menu may have changed since this effect ran.
        preview((timer ? pending : zoomValue.current) * factor, x, y)
      },
    })
    const distance = (touches: TouchList) =>
      Math.hypot(
        touches[0].clientX - touches[1].clientX,
        touches[0].clientY - touches[1].clientY
      )
    const touchStart = (event: TouchEvent) => {
      if (event.touches.length === 2 && !gesturing) {
        base = zoomValue.current
        touchDistance = distance(event.touches)
      }
    }
    const touchMove = (event: TouchEvent) => {
      if (event.touches.length !== 2 || !touchDistance || gesturing) return
      event.preventDefault()
      preview(
        (base * distance(event.touches)) / touchDistance,
        (event.touches[0].clientX + event.touches[1].clientX) / 2,
        (event.touches[0].clientY + event.touches[1].clientY) / 2
      )
      clearTimeout(timer)
    }
    const touchEnd = () => {
      if (touchDistance && !gesturing) {
        touchDistance = 0
        commit()
      }
    }
    viewport.addEventListener('touchstart', touchStart, { passive: true })
    viewport.addEventListener('touchmove', touchMove, { passive: false })
    viewport.addEventListener('touchend', touchEnd)
    viewport.addEventListener('touchcancel', touchEnd)
    return () => {
      clearTimeout(timer)
      stopZoom()
      viewport.removeEventListener('touchstart', touchStart)
      viewport.removeEventListener('touchmove', touchMove)
      viewport.removeEventListener('touchend', touchEnd)
      viewport.removeEventListener('touchcancel', touchEnd)
    }
  }, [host, zoom])
  return { zoom, zoomTo }
}
