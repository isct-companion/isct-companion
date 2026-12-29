import { useCallback, useRef, type RefObject } from "react";
import { useCallbackRef, useScrollIntoView } from "@mantine/hooks";
import { settle } from "../../generated/design/motion";

/** The damping of the settle the phones' pages use (design/tokens
 * `motion.gesture.settle-bounce`): it springs a little past its place. */
const DAMPING = 1 - settle.bounce;
/** Long jumps are softer, down to this share of the slow length's spring. */
const SOFTEST = 0.55;
const NATURAL = (2 * Math.PI) / settle.duration;
/** Seconds until the softest spring is at rest. Mantine takes the duration
 * before it knows the distance, so every scroll gets this one; a stiffer
 * spring is there sooner and holds. */
const SPRING_SECONDS = 10 / (DAMPING * SOFTEST * NATURAL);

/** The slow length's spring, softer for longer distances, so a long jump
 * never looks frantic. */
export function stiffnessFor(distance: number) {
  return (
    NATURAL *
    Math.min(1, Math.max(SOFTEST, Math.sqrt(520 / Math.max(1, distance))))
  );
}

/** How much of its way a spring set off from rest has gone after `seconds`. */
export function springAt(seconds: number, stiffness: number) {
  const swing = Math.sqrt(1 - DAMPING * DAMPING);
  const phase = swing * stiffness * seconds;
  return (
    1 -
    Math.exp(-DAMPING * stiffness * seconds) *
      (Math.cos(phase) + (DAMPING / swing) * Math.sin(phase))
  );
}

type Alignment = "start" | "end";

/**
 * Mantine's `useScrollIntoView` moving `host` along that spring. Added here:
 * a target past the end of the content springs to that end, and `stop` for the
 * input Mantine does not stop at (it knows the wheel and touch).
 */
export function useSpringScroll(
  host: RefObject<HTMLElement | null>,
  onEnd: () => void,
) {
  const motion = useRef({ moving: false, end: 0, distance: 0, reach: 1 });
  const ended = () => {
    motion.current.moving = false;
    onEnd();
  };
  const easing = useCallback((t: number) => {
    const { distance, reach } = motion.current;
    return t < 1
      ? reach * springAt(t * SPRING_SECONDS, stiffnessFor(distance))
      : reach;
  }, []);
  const { scrollableRef, targetRef, scrollIntoView, cancel } =
    useScrollIntoView<HTMLElement, HTMLElement>({
      duration: SPRING_SECONDS * 1000,
      easing,
      onScrollFinish: ended,
      onScrollCancel: ended,
    });
  const stop = useCallbackRef(() => {
    if (!motion.current.moving) return;
    cancel();
    ended();
  });

  /** Brings a section's start to the top, or its end to the bottom, and
   * answers where that leaves the outline. */
  const moveTo = (target: HTMLElement, alignment: Alignment) => {
    const element = host.current!;
    const view = element.getBoundingClientRect();
    const box = target.getBoundingClientRect();
    const asked =
      alignment === "start" ? box.top - view.top : box.bottom - view.bottom;
    const from = element.scrollTop;
    const last = Math.max(0, element.scrollHeight - element.clientHeight);
    const end = Math.max(0, Math.min(from + asked, last));
    motion.current = {
      moving: true,
      end,
      distance: Math.abs(end - from),
      reach: asked ? (end - from) / asked : 1,
    };
    scrollableRef.current = element;
    targetRef.current = target;
    scrollIntoView({ alignment });
    return end;
  };

  /** Is there at once, for a page about to be hidden, which runs no frames. */
  const arrive = () => {
    stop();
    if (host.current) host.current.scrollTop = motion.current.end;
  };
  const moving = () => motion.current.moving;
  return { moveTo, stop, arrive, moving };
}

/**
 * The section being read, as its index in `tops` (ascending): the one that
 * starts at the outline's top, where opening a lesson puts it, else the last
 * whose top has reached the upper third. Without the first rule, a lesson
 * shorter than that third would give way to the next one as soon as it opens.
 */
export function sectionAt(
  top: number,
  height: number,
  tops: number[],
): number | undefined {
  const opened = tops.findIndex((start) => Math.abs(start - top) <= 2);
  if (opened >= 0) return opened;
  const reached = tops.filter((start) => start <= top + height / 3).length;
  return reached > 0 ? reached - 1 : undefined;
}

/** Where sections pull: bands at the outline's edges, as fractions of its height. */
export const GRAVITY = { nearTop: 0.2, beyondTop: 0.15, nearBottom: 0.2 };

/**
 * Where a resting outline settles, given the tops of its sections. Inside a
 * section nothing pulls. With a boundary near the top (or just above it) the
 * new section brings its start to the top; with one near the bottom the old
 * section brings its end to the bottom. A start near the top wins over any
 * end near the bottom, so a section shorter than the outline shows from its
 * beginning; otherwise the nearer pull wins. `undefined` when nothing pulls.
 */
export function gravityTarget(
  top: number,
  height: number,
  tops: number[],
  scrollHeight = Infinity,
): { section: number; alignment: Alignment; top: number } | undefined {
  type Pull = { away: number; section: number; to: number };
  const nearest = (pulls: Pull[]) =>
    pulls.sort((left, right) => left.away - right.away)[0];
  const starts: Pull[] = [];
  const ends: Pull[] = [];
  for (let section = 1; section < tops.length; section++) {
    const boundary = tops[section];
    const at = boundary - top;
    if (at >= -GRAVITY.beyondTop * height && at <= GRAVITY.nearTop * height)
      starts.push({ away: Math.abs(at), section, to: boundary });
    else if (at >= (1 - GRAVITY.nearBottom) * height && at <= height)
      ends.push({
        away: height - at,
        section: section - 1,
        to: boundary - height,
      });
  }
  const start = nearest(starts);
  const pull = start ?? nearest(ends);
  if (!pull) return undefined;
  const to = Math.max(0, Math.min(pull.to, scrollHeight - height));
  return Math.abs(to - top) < 2
    ? undefined
    : { section: pull.section, alignment: start ? "start" : "end", top: to };
}
