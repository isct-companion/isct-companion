import { useCallback } from "react";
import { useNavigate, type NavigateOptions, type To } from "react-router";

import { clearZoom } from "../features/timetable/course-zoom";

/**
 * Page changes switch at once and the new page enters by CSS
 * (`data-page-enters`, shell.module.scss). React's <ViewTransition> would hold
 * the next page change until the running one ends and cancel a course zoom,
 * so only that zoom asks for a View Transition. Any other navigation ends the
 * zoom that is still paired.
 */
export function usePageNavigate() {
  const navigate = useNavigate();
  return useCallback(
    (to: To, options?: NavigateOptions) => {
      if (!options?.viewTransition) clearZoom();
      return navigate(to, options);
    },
    [navigate],
  );
}
