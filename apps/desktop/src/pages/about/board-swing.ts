// The app has no animation library, and one page does not justify adding one
// for this.
const HOVER_TILT = 7 // degrees toward the mouse at the edge of the toy
const MAX_DRAG = 16 // degrees
const DRAG_START = 12 // drawing units before a press counts as a drag
// Under-damped on purpose, so the board swings back and forth before resting.
const STIFFNESS = 170
const DAMPING = 4.5
const NUDGES = 3 // self-nudges while nobody has touched it

const between = (value: number, limit: number) => Math.max(-limit, Math.min(limit, value))

/** The board's motion: a damped spring stepped per frame, which `turn` draws.
 * It lives outside React state because it changes every frame. */
export const boardSwing = (turn: (angle: number) => void) => {
  let angle = 0
  let velocity = 0
  let lean = 0
  let hover = 0
  let frame = 0
  let last = 0
  let nudge = 0
  let still = false
  let drag: { id: number; x: number; from: number; moved: boolean; at: number } | null =
    null

  const step = (now: number) => {
    const seconds = Math.min(0.032, (now - last) / 1000 || 0.016)
    const target = lean + hover
    last = now
    if (!drag?.moved) {
      velocity += (-STIFFNESS * (angle - target) - DAMPING * velocity) * seconds
      angle += velocity * seconds
    }
    if (drag?.moved || Math.abs(angle - target) > 0.02 || Math.abs(velocity) > 0.05) {
      turn(angle)
      frame = requestAnimationFrame(step)
    } else rest()
  }
  const rest = () => {
    angle = lean + hover
    velocity = 0
    frame = 0
    turn(angle)
  }
  const run = () => {
    if (still) return rest()
    if (frame) return
    last = performance.now()
    frame = requestAnimationFrame(step)
  }
  const push = (by: number) => {
    velocity += by
    run()
  }
  const stopNudges = () => window.clearTimeout(nudge)
  const nudgeAgain = (done: number) => {
    if (still || done >= NUDGES) return
    nudge = window.setTimeout(() => {
      push(done % 2 ? -45 : 45)
      nudgeAgain(done + 1)
    }, 4500)
  }

  return {
    /** A swing as the page appears, then a few nudges until the first touch. */
    start: () => {
      still = window.matchMedia('(prefers-reduced-motion: reduce)').matches
      angle = lean + hover - (still ? 0 : 6)
      run()
      nudgeAgain(0)
    },
    stop: () => {
      stopNudges()
      cancelAnimationFrame(frame)
      frame = 0
      drag = null
      hover = 0
    },
    stopNudges,
    push,
    /** Where the board comes to rest, in degrees. */
    leanTo: (degrees: number) => {
      lean = degrees
      run()
    },
    /** Tips toward a mouse at `side`, from -1 at the left edge to 1. */
    tilt: (side: number) => {
      hover = between(side, 1) * HOVER_TILT
      run()
    },
    grab: (id: number, x: number) => {
      drag = { id, x, from: angle, moved: false, at: performance.now() }
    },
    isHeldBy: (id: number) => drag?.id === id,
    /** Moves what is held to `x`; whether that is a drag by now. */
    pull: (x: number) => {
      if (!drag) return false
      const distance = x - drag.x
      if (!drag.moved && Math.abs(distance) < DRAG_START) return false
      drag.moved = true
      if (still) return true
      const next = between(drag.from + distance * 0.06, MAX_DRAG)
      const now = performance.now()
      velocity = ((next - angle) / Math.max(0.008, (now - drag.at) / 1000)) * 0.6
      drag.at = now
      angle = next
      run()
      return true
    },
    /** Lets go; whether it had been dragged, not just pressed. */
    release: () => {
      const dragged = drag?.moved ?? false
      drag = null
      if (dragged) run()
      return dragged
    },
  }
}
