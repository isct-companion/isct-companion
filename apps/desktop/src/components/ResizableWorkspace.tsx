import {
  useLayoutEffect,
  useRef,
  type KeyboardEvent,
  type MouseEvent,
  type ReactNode,
  type RefObject,
} from 'react'
import { PanelLeft } from 'lucide-react'
import { Splitter } from '@mantine/core'
import {
  useLocalStorage,
  type SplitterPaneSize,
  type UseSplitterReturnValue,
} from '@mantine/hooks'
import { t } from '@app/i18n'
import styles from './resizable-workspace.module.scss'
import { IconButton } from './ui'

/** A number is pixels, which the pane keeps when the window resizes; a
 * percentage is a share of the workspace. */
type Size = number | `${number}%`
/** Folds and unfolds the first pane, as `toggleCollapse(0)`. */
export type WorkspaceSplitter = UseSplitterReturnValue

const paneSize = (size: Size): SplitterPaneSize =>
  typeof size === 'number' ? `${size}px` : size
const isPercent = (size: Size | undefined) => typeof size === 'string'
/** What is left beside a share; beside pixels, any share is all the rest. */
const rest = (size: Size | undefined): Size =>
  isPercent(size) ? `${100 - parseFloat(size as string)}%` : '100%'
const isFolded = (size: SplitterPaneSize) => parseFloat(String(size)) === 0

/** The layout kept before the desktop split panes with Mantine, two shares in
 * percent by pane id. Read once, then removed. */
const takeOldLayout = (id: string) => {
  const key = `react-resizable-panels:workspace:${id}`
  const saved = localStorage.getItem(key)
  if (!saved) return
  localStorage.removeItem(key)
  const layout = JSON.parse(saved) as Record<string, unknown>
  const shares = [layout[`${id}-first`], layout[`${id}-second`]]
  if (shares.every((share) => typeof share === 'number'))
    return shares as [number, number]
}

interface ResizableWorkspaceProps {
  id: string
  enabled: boolean
  children: [ReactNode, ReactNode]
  firstSize?: Size
  secondSize?: Size
  firstMin?: Size
  secondMin?: Size
  firstMax?: Size
  secondMax?: Size
  firstCollapsible?: boolean
  splitterRef?: RefObject<WorkspaceSplitter | null>
  onFirstCollapse?: (collapsed: boolean) => void
}

/** Two panes and the line between them, on Mantine's Splitter. The layout
 * stays mounted while resizing is off, preserving readers and editors. */
export function ResizableWorkspace({
  id,
  enabled,
  children,
  firstSize,
  secondSize,
  firstMin = '20%',
  secondMin = '30%',
  firstMax = '75%',
  firstCollapsible = false,
  secondMax = firstCollapsible ? '100%' : '80%',
  splitterRef,
  onFirstCollapse,
}: ResizableWorkspaceProps) {
  const root = useRef<HTMLDivElement>(null)
  const ownSplitter = useRef<WorkspaceSplitter>(null)
  const splitter = splitterRef ?? ownSplitter
  const defaults = [
    paneSize(firstSize ?? rest(secondSize)),
    paneSize(secondSize ?? rest(firstSize)),
  ] as const
  // No default here: the hook would write it to storage at once.
  const [saved, setSizes] = useLocalStorage<SplitterPaneSize[] | undefined>({
    key: `workspace-split:${id}`,
    defaultValue: undefined,
    getInitialValueInEffect: false,
  })
  const sizes = saved ?? [...defaults]
  const collapsed = firstCollapsible && isFolded(sizes[0])

  useLayoutEffect(() => {
    // Without a width (resizing is off) the shares cannot become pixels yet.
    const width = root.current?.offsetWidth
    const shares = width && takeOldLayout(id)
    if (!shares) return
    setSizes(
      [firstSize, secondSize].map((size, index) =>
        typeof size === 'number'
          ? `${(shares[index] / 100) * width}px`
          : `${shares[index]}%`
      ) as SplitterPaneSize[]
    )
  }, [id, enabled, firstSize, secondSize, setSizes])
  useLayoutEffect(() => onFirstCollapse?.(collapsed), [collapsed, onFirstCollapse])

  /** Home, or Left at the smallest width, folds a pane that can fold; Mantine
   * stops at its minimum. */
  const foldByKey = (event: KeyboardEvent<HTMLElement>) => {
    if (!firstCollapsible || collapsed) return
    const handle = event.currentTarget
    const value = (name: string) => Number(handle.getAttribute(name))
    const atMin = value('aria-valuenow') <= value('aria-valuemin')
    if (event.key !== 'Home' && !(event.key === 'ArrowLeft' && atMin)) return
    event.preventDefault()
    event.stopPropagation()
    splitter.current?.collapse(0)
  }

  // The Splitter holds its limits while it is dragged; these also hold them
  // when the window resizes.
  const limits = collapsed
    ? undefined
    : {
        minWidth: `max(${paneSize(firstMin)}, 100% - ${paneSize(secondMax)})`,
        maxWidth: `min(${paneSize(firstMax)}, 100% - ${paneSize(secondMin)})`,
      }
  // With resizing off, the page's own layout owns presentation.
  const pane = enabled
    ? ({ display: 'flex', className: styles.pane } as const)
    : ({ display: 'contents' } as const)
  return (
    <Splitter
      ref={root}
      flex={1}
      w="100%"
      miw={0}
      mih={0}
      display={enabled ? undefined : 'contents'}
      splitterRef={splitter}
      sizes={sizes}
      onSizeChange={setSizes}
      step={5}
      withHandle={false}
      classNames={{ handle: styles.handle }}
      // A cursor set on the whole document competes with a native WKWebView's.
      onResizeStart={() => document.body.style.removeProperty('cursor')}
      // Mantine's own reset splits the width by the ratio of the two defaults,
      // which has no meaning between pixels and a share.
      resetOnDoubleClick={false}
      getHandleProps={() => ({
        disabled: !enabled,
        display: enabled && !collapsed ? undefined : 'none',
        'aria-label': t('resizableWorkspace.resizeWorkspace'),
        title: t('resizableWorkspace.dragToResizeDoubleClick'),
        // A drag goes on over a frame and past the window's edge.
        onPointerDown: (event) => event.currentTarget.setPointerCapture(event.pointerId),
        onDoubleClick: () => setSizes([...defaults]),
        onKeyDownCapture: foldByKey,
      })}
    >
      <Splitter.Pane
        {...pane}
        style={limits}
        defaultSize={defaults[0]}
        min={paneSize(firstMin)}
        max={paneSize(firstMax)}
        collapsible={firstCollapsible}
        // Dragged this far past its smallest width, it folds.
        collapseThreshold={
          typeof firstMin === 'number' ? `${firstMin - 48}px` : undefined
        }
      >
        {children[0]}
      </Splitter.Pane>
      <Splitter.Pane
        {...pane}
        defaultSize={defaults[1]}
        min={paneSize(secondMin)}
        max={paneSize(secondMax)}
      >
        {children[1]}
      </Splitter.Pane>
    </Splitter>
  )
}

/** The button moves between the sidebar and the content, so a press from the
 * keyboard hands its focus to the one now shown. */
const focusVisibleToggle = (controls: string, wasCollapsed: boolean) => {
  if (document.activeElement !== document.body) return
  const sidebar = document.getElementById(controls)
  if (!sidebar) return
  const toggles = document.querySelectorAll<HTMLButtonElement>(
    `button[aria-controls="${CSS.escape(controls)}"]`
  )
  for (const toggle of toggles) {
    if (sidebar.contains(toggle) !== wasCollapsed) continue
    toggle.focus({ preventScroll: true })
    if (document.activeElement === toggle) break
  }
}

interface WorkspaceSidebarToggleProps {
  splitter: RefObject<WorkspaceSplitter | null>
  collapsed: boolean
  /** The id of the first pane's content. */
  controls: string
  onToggle?: () => void
}

/** The button that folds a collapsible first pane away and back, as a Mac
 * app's sidebar button does. */
export function WorkspaceSidebarToggle({
  splitter,
  collapsed,
  controls,
  onToggle,
}: WorkspaceSidebarToggleProps) {
  const toggle = (event: MouseEvent) => {
    onToggle?.()
    splitter.current?.toggleCollapse(0)
    if (event.detail !== 0) return
    requestAnimationFrame(() => {
      focusVisibleToggle(controls, collapsed)
      // Resizing a narrow reader can move the control again after paint.
      requestAnimationFrame(() => focusVisibleToggle(controls, collapsed))
    })
  }
  return (
    <IconButton
      label={t('common.toggleSidebar')}
      aria-expanded={!collapsed}
      aria-controls={controls}
      onClick={toggle}
    >
      <PanelLeft size={17} aria-hidden />
    </IconButton>
  )
}
