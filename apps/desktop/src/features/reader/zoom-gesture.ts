/** WebKit's pinch events, which TypeScript's DOM types leave out. */
type PinchEvent = Event & { scale: number; clientX: number; clientY: number };

/**
 * Zoom by hand over `element`: Mantine has no pinch or zoom. Ctrl-wheel (and a
 * trackpad pinch, which Chromium reports that way) and WebKit's gesture
 * events; a plain wheel keeps scrolling. `pinch` is given the scale since
 * `start`, `wheel` the factor of one step.
 */
export function listenForZoom(
  element: HTMLElement,
  handlers: {
    start: () => void;
    pinch: (scale: number, x: number, y: number) => void;
    end?: () => void;
    wheel: (factor: number, x: number, y: number) => void;
  },
) {
  const listeners = new AbortController();
  const on = (type: string, run: (event: Event) => void) =>
    element.addEventListener(type, run, {
      passive: false,
      signal: listeners.signal,
    });
  on("wheel", (event) => {
    const { ctrlKey, deltaY, clientX, clientY } = event as WheelEvent;
    if (!ctrlKey) return;
    event.preventDefault();
    handlers.wheel(Math.exp(-deltaY * 0.01), clientX, clientY);
  });
  on("gesturestart", (event) => {
    event.preventDefault();
    handlers.start();
  });
  on("gesturechange", (event) => {
    event.preventDefault();
    const { scale, clientX, clientY } = event as PinchEvent;
    handlers.pinch(scale, clientX, clientY);
  });
  on("gestureend", (event) => {
    event.preventDefault();
    handlers.end?.();
  });
  return () => listeners.abort();
}
