import { useEffect } from "react";
import { onWidgetRoute } from "@app/platform/widget-links";
import type { usePageNavigate } from "@app/features/navigation";
import { paths } from "@app/lib/paths";

/** Opens what a desktop widget was clicked on. `showAssignments` asks Lecture
 * Desk for the quarter's list. */
export function useWidgetRoutes(
  storeReady: boolean,
  navigate: ReturnType<typeof usePageNavigate>,
  showAssignments: (request: number) => void,
) {
  useEffect(() => {
    if (!storeReady) return;
    return onWidgetRoute((route) => {
      switch (route.kind) {
        case "course":
          void navigate(paths.lectures(route.courseId));
          break;
        case "exam":
          void navigate(paths.exam(route.key, route.term));
          break;
        case "assignment":
          if (route.courseId) {
            void navigate(paths.lectures(route.courseId, route.id));
            break;
          }
          showAssignments(Date.now());
          void navigate(paths.lectures());
          break;
        case "assignments":
        case "unavailableAssignment":
          showAssignments(Date.now());
          void navigate(paths.lectures());
          break;
        case "sync":
          void navigate(paths.settings("accounts"));
          break;
        case "unavailableCourse":
        case "timetable":
          void navigate(paths.timetable());
          break;
      }
    });
  }, [storeReady, navigate, showAssignments]);
}
