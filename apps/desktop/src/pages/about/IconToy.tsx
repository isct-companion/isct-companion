import { useEffect, useRef, useState, type PointerEvent } from 'react'
import clsx from 'clsx'
import { boardSwing } from './board-swing'
import {
  CELLS,
  FACE,
  OUTLINE,
  PIVOT_INNER_X,
  PIVOT_X,
  PIVOT_Y,
  SILHOUETTE,
  SKEW,
} from './icon-toy-shape'
import styles from './about.module.scss'

const VIEW_X = 170
const VIEW_WIDTH = 920
const LEAN = 0.022 // degrees per unit of torque
const MAX_LEAN = 12
const STORAGE_KEY = 'isct-companion-about-toy'

/** The cells lit in the icon as shipped: its rest position. */
const SHIPPED = [2, 10]
/** The empty cell that glows until the first touch. */
const HINT = 4

const torqueOf = (lit: readonly number[]) =>
  lit.reduce((sum, index) => sum + CELLS[index][0] - PIVOT_INNER_X, 0)
const REST_TORQUE = torqueOf(SHIPPED)
const leanOf = (lit: readonly number[]) =>
  Math.max(-MAX_LEAN, Math.min(MAX_LEAN, (torqueOf(lit) - REST_TORQUE) * LEAN))

const isCell = (value: unknown) =>
  Number.isInteger(value) && Number(value) >= 0 && Number(value) < CELLS.length

/** The lit cells from the last visit; a convenience for this device only, so
 * a missing or unreadable entry is the icon as shipped. */
const storedCells = (): number[] => {
  try {
    const stored: unknown = JSON.parse(localStorage.getItem(STORAGE_KEY) ?? 'null')
    if (Array.isArray(stored) && stored.every(isCell)) return stored as number[]
  } catch {
    // Unreadable storage: start from the icon as shipped.
  }
  return SHIPPED
}

interface IconToyProps {
  className?: string
}

/** The app icon as a toy, the same one isctcomp.app shows: a timetable board
 * balanced on its stand. Tap a cell to add a class and the board leans toward
 * the heavier side; drag it, or hover over it with a mouse, to rock it. Until
 * someone touches it, one cell glows and the board nudges itself now and then. */
export function IconToy({ className }: IconToyProps) {
  const [lit, setLit] = useState(storedCells)
  const [idle, setIdle] = useState(true)
  const [dragging, setDragging] = useState(false)
  const svg = useRef<SVGSVGElement>(null)
  const board = useRef<SVGGElement>(null)
  const [swing] = useState(() =>
    boardSwing((angle) =>
      board.current?.setAttribute(
        'transform',
        `rotate(${angle.toFixed(2)} ${PIVOT_X} ${PIVOT_Y})`
      )
    )
  )

  useEffect(() => {
    try {
      localStorage.setItem(STORAGE_KEY, JSON.stringify(lit))
    } catch {
      // Without storage the board simply starts as shipped next time.
    }
    swing.leanTo(leanOf(lit))
  }, [lit, swing])
  useEffect(() => {
    swing.start()
    return swing.stop
  }, [swing])

  const engage = () => {
    if (!idle) return
    setIdle(false)
    swing.stopNudges()
  }
  const toggle = (cell: number) =>
    setLit((now) =>
      now.includes(cell) ? now.filter((index) => index !== cell) : [...now, cell]
    )
  /** The pointer's place in the drawing's units. */
  const drawingX = ({ clientX }: PointerEvent) => {
    const box = svg.current?.getBoundingClientRect()
    return box ? VIEW_X + (clientX - box.left) * (VIEW_WIDTH / box.width) : PIVOT_X
  }

  const press = (event: PointerEvent) => {
    if (event.button !== 0) return
    engage()
    swing.grab(event.pointerId, drawingX(event))
  }
  const move = (event: PointerEvent) => {
    if (swing.isHeldBy(event.pointerId)) {
      if (swing.pull(drawingX(event))) setDragging(true)
      return
    }
    // A mouse hovering over the toy tips the board toward it.
    if (event.pointerType !== 'mouse') return
    const box = event.currentTarget.getBoundingClientRect()
    swing.tilt(((event.clientX - box.left) / box.width) * 2 - 1)
  }
  const letGo = () => {
    const dragged = swing.release()
    if (dragged) setDragging(false)
    return dragged
  }
  const lift = (event: PointerEvent) => {
    if (!swing.isHeldBy(event.pointerId) || letGo()) return
    const target = event.target as Element
    const cell = target.closest<SVGPathElement>('[data-cell]')
    if (cell) toggle(Number(cell.dataset.cell))
    // A tap on the board pushes the side that was tapped.
    else if (svg.current?.contains(target))
      swing.push(drawingX(event) > PIVOT_X ? 70 : -70)
  }

  return (
    <figure
      className={clsx(
        styles.iconToy,
        idle && styles.idle,
        dragging && styles.dragging,
        className
      )}
      aria-hidden
      onPointerEnter={engage}
      onPointerDown={press}
      onPointerMove={move}
      onPointerUp={lift}
      // Leaving the toy ends tracking: the board lets go and swings back.
      onPointerLeave={(event) => {
        swing.tilt(0)
        if (swing.isHeldBy(event.pointerId)) letGo()
      }}
      onPointerCancel={() => {
        swing.tilt(0)
        letGo()
      }}
    >
      <svg ref={svg} viewBox={`${VIEW_X} 250 ${VIEW_WIDTH} 780`}>
        <defs>
          <clipPath id="iconToy-sil">
            <path d={SILHOUETTE} />
          </clipPath>
          <clipPath id="iconToy-in">
            <path d={FACE} />
          </clipPath>
          <clipPath id="iconToy-half">
            <path d="M-3634.5,1528.5 L4950.5,-443.5 L4055,-4341.9 L-4529.9,-2370 Z" />
          </clipPath>
        </defs>
        <g ref={board}>
          <g transform={SKEW}>
            <path
              className={styles.iconToyStand}
              d="M522,832 L682,905 L795,770"
              fill="none"
              strokeWidth="34"
              strokeLinecap="round"
              strokeLinejoin="round"
            />
            <path className={styles.iconToyPanel} d={SILHOUETTE} />
            <path
              className={styles.iconToyTop}
              d={SILHOUETTE}
              clipPath="url(#iconToy-half)"
            />
            <g clipPath="url(#iconToy-in)">
              {CELLS.map(([, path], index) => (
                <path
                  key={index}
                  data-cell={index}
                  className={clsx(
                    styles.iconToyCell,
                    lit.includes(index) && styles.on,
                    index === HINT && styles.hint
                  )}
                  d={path}
                />
              ))}
            </g>
            <line
              className={styles.iconToyInk}
              x1="-28.4"
              y1="700.2"
              x2="1344.4"
              y2="384.8"
              strokeWidth="30"
              clipPath="url(#iconToy-sil)"
            />
            <path className={styles.iconToyOutline} d={OUTLINE} fillRule="evenodd" />
          </g>
        </g>
        <g transform={SKEW}>
          <path
            className={styles.iconToyStand}
            d="M324,995 L1045,832"
            strokeWidth="48"
            strokeLinecap="round"
          />
        </g>
      </svg>
    </figure>
  )
}
