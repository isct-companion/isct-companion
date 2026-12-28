import { createContext, useContext, useRef } from "react";
import { useEventListener } from "usehooks-ts";
import type { PanelImperativeHandle } from "react-resizable-panels";

/**
 * The planner's two sides: the timetable, with a course's details over it,
 * and the search, with a placed course's details over it. Right on the
 * timetable side goes to the search (or the details over it); Left at the
 * search's left edge comes back to where the keys were on the timetable side
 * (or the details over it). The search finds its edge itself and calls
 * `toTimetable` from context, which is false when the timetable side has
 * nothing to land on, and the keys stay.
 */
export const PlannerSides = createContext<{
  toTimetable: () => boolean;
} | null>(null);
export const usePlannerSides = () => useContext(PlannerSides);

/** The attribute of the element the keys land on on the search side. */
export const SIDE_HOME = "data-side-home";

/** Elements whose own arrow keys must not move the keys across. */
const ARROW_OWNERS =
  'input, textarea, select, [contenteditable="true"], [role="menu"], [role="menubar"], [role="dialog"], [role="listbox"], [role="radiogroup"], [role="tablist"], [role="slider"]';

type Key = Pick<
  KeyboardEvent,
  | "key"
  | "defaultPrevented"
  | "altKey"
  | "ctrlKey"
  | "metaKey"
  | "shiftKey"
  | "target"
  | "preventDefault"
>;

/** The props of the two sides' elements, and the context for the search. */
export function useSideKeys(
  searchPanel: React.RefObject<PanelImperativeHandle | null>,
) {
  const left = useRef<HTMLDivElement>(null);
  const right = useRef<HTMLDivElement>(null);
  const lastLeft = useRef<HTMLElement | null>(null);
  const toTimetable = () => {
    const side = left.current;
    if (!side) return false;
    const over = side.querySelector<HTMLElement>(":scope > .coursesSidePanel");
    const last = lastLeft.current;
    const target =
      (last?.isConnected && (over ?? side).contains(last) ? last : null) ??
      over ??
      side.querySelector<HTMLElement>(".ttCard button:not(:disabled)");
    target?.focus();
    return Boolean(target);
  };
  const toSearch = () => {
    const side = right.current;
    const target =
      side?.querySelector<HTMLElement>(
        ".coursesInspector > .coursesSidePanel",
      ) ?? side?.querySelector<HTMLElement>(`[${SIDE_HOME}]`);
    if (!target) return;
    if (searchPanel.current?.isCollapsed()) {
      searchPanel.current.expand();
      // The folded side is inert until the next render.
      requestAnimationFrame(() => target.focus());
    } else target.focus();
  };
  const across = (
    event: Key,
    key: "ArrowLeft" | "ArrowRight",
    go: () => unknown,
  ) => {
    if (
      event.key !== key ||
      event.defaultPrevented ||
      event.altKey ||
      event.ctrlKey ||
      event.metaKey ||
      event.shiftKey ||
      (event.target as HTMLElement).closest(ARROW_OWNERS)
    )
      return;
    event.preventDefault();
    go();
  };
  // With the focus nowhere, as after a panel closed, the arrows still cross.
  // The listener goes with the page: a hidden Activity removes it.
  useEventListener("keydown", (event) => {
    if (event.target !== document.body) return;
    across(event, "ArrowRight", toSearch);
    across(event, "ArrowLeft", toTimetable);
  });
  return {
    context: { toTimetable },
    left: {
      ref: left,
      onFocus: (event: React.FocusEvent<HTMLElement>) => {
        lastLeft.current = event.target;
      },
      onKeyDown: (event: React.KeyboardEvent) =>
        across(event, "ArrowRight", toSearch),
    },
    right: {
      ref: right,
      onKeyDown: (event: React.KeyboardEvent) =>
        across(event, "ArrowLeft", toTimetable),
    },
  };
}
