import { useEffect, useRef } from "react";

/**
 * Applies each entrance once. Revealing the retained Activity re-runs effects,
 * which must resume the page as it was rather than replay the entrance.
 */
export function useEntrance(
  request: number | string | undefined,
  apply: () => void,
) {
  const applied = useRef<number | string | undefined>(undefined);
  useEffect(() => {
    if (request === undefined || applied.current === request) return;
    applied.current = request;
    apply();
    // Only a new request applies; the callback reads that render's props.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [request]);
}
