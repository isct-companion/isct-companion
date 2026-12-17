/**
 * Zooming around a point, shared by the PDF and image readers: the spot under
 * the pointer (or the middle of the view, for the zoom buttons) stays where it
 * is while the document's size changes.
 *
 * The spot is held as a fraction of the element under it (the image, or the
 * PDF page under the pointer, so the fixed gaps between pages do not add up
 * over a long document). After the new layout, whichever containers scroll
 * along each axis move by however far that spot drifted.
 */
export type ZoomAnchor = {
  element: HTMLElement;
  fx: number;
  fy: number;
  x: number;
  y: number;
};

/** Holds the spot at client point (x, y) on `element`, as laid out now
 * (a CSS transform preview included). */
export function anchorAt(element: HTMLElement, x: number, y: number) {
  const box = element.getBoundingClientRect();
  return {
    element,
    fx: (x - box.left) / (box.width || 1),
    fy: (y - box.top) / (box.height || 1),
    x,
    y,
  } satisfies ZoomAnchor;
}

/** The middle of the part of `element` the window shows, for zooming from
 * a button. */
export function visibleCentre(element: HTMLElement) {
  const box = element.getBoundingClientRect();
  return {
    x: (Math.max(box.left, 0) + Math.min(box.right, window.innerWidth)) / 2,
    y: (Math.max(box.top, 0) + Math.min(box.bottom, window.innerHeight)) / 2,
  };
}

/** The nearest container at or above `from` that can scroll along `axis`. */
function scroller(from: HTMLElement, axis: "x" | "y") {
  for (let node: HTMLElement | null = from; node; node = node.parentElement) {
    const style = getComputedStyle(node);
    const overflow = axis === "x" ? style.overflowX : style.overflowY;
    const room =
      axis === "x"
        ? node.scrollWidth > node.clientWidth
        : node.scrollHeight > node.clientHeight;
    if (room && (overflow === "auto" || overflow === "scroll")) return node;
  }
  return undefined;
}

/** Scrolls so the anchored spot is back at the client point it was held at.
 * Call after the new size is laid out (a layout effect), before paint. */
export function restoreAnchor(anchor: ZoomAnchor) {
  const box = anchor.element.getBoundingClientRect();
  const dx = box.left + anchor.fx * box.width - anchor.x;
  const dy = box.top + anchor.fy * box.height - anchor.y;
  const across = dx ? scroller(anchor.element, "x") : undefined;
  const down = dy ? scroller(anchor.element, "y") : undefined;
  if (across) across.scrollLeft += dx;
  if (down) down.scrollTop += dy;
}
