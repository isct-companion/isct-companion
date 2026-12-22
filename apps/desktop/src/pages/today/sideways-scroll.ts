import { useCallback, useEffect, useRef, type RefObject } from "react";
import { settle } from "../../generated/design/motion";
import { springStep } from "../../features/lms/spring-scroll";

const STIFFNESS = (2 * Math.PI) / settle.duration;

/** Turns a plain wheel over `host` into a sideways scroll that settles on the
 * app's spring. A sideways wheel and a pinch stay the browser's. Returns the
 * same glide to a place of its own. */
export function useSidewaysScroll(host: RefObject<HTMLElement | null>) {
  const glide = useRef<(to: number) => void>(undefined);
  useEffect(() => {
    const element = host.current;
    if (!element) return;
    const reduced = matchMedia("(prefers-reduced-motion: reduce)");
    let frame = 0;
    let last = 0;
    let target = 0;
    let state = { position: 0, velocity: 0 };
    const stop = () => {
      cancelAnimationFrame(frame);
      frame = 0;
    };
    const tick = (now: number) => {
      const dt = Math.min(0.05, Math.max(0, now - last) / 1000);
      last = now;
      state = springStep(state.position, state.velocity, target, dt, STIFFNESS);
      const arrived =
        Math.abs(state.position - target) < 0.5 && Math.abs(state.velocity) < 8;
      element.scrollLeft = arrived ? target : state.position;
      frame = arrived ? 0 : requestAnimationFrame(tick);
    };
    const to = (next: number) => {
      const end = element.scrollWidth - element.clientWidth;
      target = Math.max(0, Math.min(next, end));
      if (reduced.matches) {
        stop();
        element.scrollLeft = target;
      } else if (!frame) {
        state = { position: element.scrollLeft, velocity: 0 };
        last = performance.now();
        frame = requestAnimationFrame(tick);
      }
    };
    const wheel = (event: WheelEvent) => {
      if (event.ctrlKey) return;
      if (Math.abs(event.deltaX) > Math.abs(event.deltaY)) return stop();
      event.preventDefault();
      to((frame ? target : element.scrollLeft) + event.deltaY);
    };
    glide.current = (next) => {
      // From far away it starts nearby, not past everything in between.
      const reach = 2 * element.clientWidth;
      const from = element.scrollLeft;
      stop();
      element.scrollLeft = Math.max(next - reach, Math.min(from, next + reach));
      to(next);
    };
    element.addEventListener("wheel", wheel, { passive: false });
    element.addEventListener("pointerdown", stop);
    element.addEventListener("keydown", stop);
    return () => {
      stop();
      element.removeEventListener("wheel", wheel);
      element.removeEventListener("pointerdown", stop);
      element.removeEventListener("keydown", stop);
    };
  }, [host]);
  return useCallback((to: number) => glide.current?.(to), []);
}
