import { useCallback } from "react";
import { useNavigate, type NavigateOptions, type To } from "react-router";

import { clearZoom } from "../components/timetable/course-zoom";

/**
 * Page changes switch at once and the new page enters by CSS
 * (`data-page-enters`, shell.module.scss): a View Transition takes the clicks while
 * it starts, so only a course zoom asks for one. Any other navigation ends
 * the zoom that is still paired.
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
