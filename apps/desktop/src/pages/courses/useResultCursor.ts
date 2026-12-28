import { useEffect, useRef, useState } from "react";
import type { Virtualizer } from "@tanstack/react-virtual";
import type { FinderRowView } from "../../platform/finder-query";
import { finderCellId } from "./FinderParts";
import { usePlannerSides } from "./sides";

/** A course of the search results and one of its cells: `finderCellId`'s
 * column, 0 its tick, 1 the course, 2 its Add. */
type ResultCell = { index: number; column: number };

/**
 * The course the arrow keys are on in the search results, and its cell. The
 * focus stays in the search box, so typing goes on there. Enter on an empty
 * box comes down here (`enter`); Up and Down move between courses and the
 * list scrolls along, Left and Right between a course's cells, and Enter does
 * what a click on the cell does. Up from the first course, Tab or Escape go
 * back to the box. Left from a tick goes on to the timetable side, and coming
 * back (`resume`) finds the keys where they were. A new search starts over.
 */
export type ResultCursor = ReturnType<typeof useResultCursor>;

export function useResultCursor({
  rows,
  virtualRows,
  search,
  loadMore,
}: {
  rows: FinderRowView[];
  virtualRows: Virtualizer<HTMLDivElement, Element>;
  /** Changes with the search's conditions. */
  search: string;
  loadMore: () => void;
}) {
  const toTimetable = usePlannerSides()?.toTimetable;
  const [cursor, setCursor] = useState<ResultCell | null>(null);
  const back = useRef<ResultCell | null>(null);
  const at =
    cursor && rows.length
      ? {
          index: Math.min(cursor.index, rows.length - 1),
          column: cursor.column,
        }
      : null;
  useEffect(() => {
    setCursor(null);
    back.current = null;
    virtualRows.scrollElement?.scrollTo?.({ top: 0 });
  }, [search]); // eslint-disable-line react-hooks/exhaustive-deps
  // The course the keys are on stays in view, below the group heading held
  // at the top.
  useEffect(() => {
    const scroller = virtualRows.scrollElement;
    const item = at && virtualRows.measurementsCache[at.index];
    if (!scroller || !item) return;
    const heading =
      scroller.querySelector<HTMLElement>(".finderPinned .finderGroup")
        ?.offsetHeight ?? 0;
    if (item.start - heading < scroller.scrollTop)
      virtualRows.scrollToOffset(Math.max(0, item.start - heading));
    else if (item.end > scroller.scrollTop + scroller.clientHeight)
      virtualRows.scrollToOffset(item.end - scroller.clientHeight);
  }, [at?.index]); // eslint-disable-line react-hooks/exhaustive-deps

  /** The keys while they are on a course; true when handled. */
  const onKey = (event: React.KeyboardEvent) => {
    if (!at) return false;
    const go = (index: number, column = at.column) =>
      setCursor({ index, column });
    switch (event.key) {
      case "ArrowUp":
        if (at.index > 0) go(at.index - 1);
        else setCursor(null);
        return true;
      case "ArrowDown":
        if (at.index < rows.length - 1) go(at.index + 1);
        else loadMore();
        return true;
      case "ArrowLeft":
      case "ArrowRight": {
        const column = at.column + (event.key === "ArrowLeft" ? -1 : 1);
        if (column >= 0) go(at.index, Math.min(2, column));
        else if (toTimetable?.()) back.current = at;
        return true;
      }
      case "Enter":
      case " ":
        // Ctrl+Enter adds the ticked courses, as in the box.
        if (event.metaKey || event.ctrlKey) return false;
        document
          .getElementById(finderCellId(rows[at.index]!.course.id, at.column))
          ?.click();
        return true;
      case "Tab":
      case "Escape":
      case "Backspace":
      case "Delete":
        // Back to the box; Backspace there removes nothing yet.
        setCursor(null);
        return true;
      default:
        // Typing goes on in the box; other keys leave the course as it is.
        if (event.key.length === 1 && !event.ctrlKey && !event.metaKey)
          setCursor(null);
        return false;
    }
  };
  return {
    at,
    onKey,
    /** Comes down to the Add of the first course in view. */
    enter: () =>
      setCursor({ index: virtualRows.range?.startIndex ?? 0, column: 2 }),
    clear: () => setCursor(null),
    /** Back from the timetable side: true when the keys were on a course. */
    resume: () => {
      const was = back.current;
      back.current = null;
      if (was) setCursor(was);
      return was !== null;
    },
  };
}
