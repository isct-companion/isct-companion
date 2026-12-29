import { useEffect, useRef, useState, type FocusEvent, type KeyboardEvent } from 'react'
import type { WorkspaceSplitter } from '@app/components/ResizableWorkspace'

/** The list beside the open lecture. Folded away, it floats back over the page
 * while the rail's button or the list itself has the pointer or the focus. */
export function useFoldingList(active: boolean, railHovered: boolean) {
  const splitter = useRef<WorkspaceSplitter>(null)
  const [collapsed, setCollapsed] = useState(false)
  const [floating, setFloating] = useState(false)
  const [hovered, setHovered] = useState(false)
  const [focused, setFocused] = useState(false)
  useEffect(() => {
    if (!active || !collapsed) {
      setFloating(false)
      return
    }
    if (railHovered || hovered || focused) {
      setFloating(true)
      return
    }
    // Bridge the gap between the rail and the floating list.
    const timer = window.setTimeout(() => setFloating(false), 200)
    return () => window.clearTimeout(timer)
  }, [active, collapsed, railHovered, hovered, focused])

  const hide = () => setFloating(false)
  const reset = () => {
    hide()
    setFocused(false)
    setHovered(false)
  }
  const hideOnEscape = (event: KeyboardEvent) => {
    if (event.key !== 'Escape' || !floating) return
    hide()
    setFocused(false)
  }
  return {
    splitter,
    collapsed,
    setCollapsed,
    floating: collapsed && floating,
    hide,
    reset,
    hideOnEscape,
    listProps: {
      inert: collapsed && !floating,
      onPointerEnter: () => setHovered(true),
      onPointerLeave: () => setHovered(false),
      onFocusCapture: () => setFocused(true),
      onBlurCapture: (event: FocusEvent) => {
        if (!event.currentTarget.contains(event.relatedTarget)) setFocused(false)
      },
    },
  }
}
