/**
 * Opening a course from a timetable block or a Today row morphs that element
 * into the course page's title (slotledger approach/motion-course-zoom).
 * react-router's View Transition, which only this asks for, pairs the two by
 * one shared `view-transition-name`; the pairing lives from the click until
 * back has reversed it or any other navigation starts (features/navigation.ts).
 * Hidden kept pages are not captured, so the source and the title never count
 * as duplicates.
 */
const NAME = "course-zoom";
let source: HTMLElement | null = null;

export function zoomFrom(element: HTMLElement) {
  clearZoom();
  if (!("startViewTransition" in document)) return;
  source = element;
  element.style.viewTransitionName = NAME;
  document.documentElement.dataset.courseZoom = "";
}

/** Whether the page change under way is a course zoom, in either direction. */
export const zoomArmed = () => source !== null;

export function clearZoom() {
  if (source) source.style.viewTransitionName = "";
  source = null;
  delete document.documentElement.dataset.courseZoom;
}
