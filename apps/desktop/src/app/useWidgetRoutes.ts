import { useEffect, useRef } from "react";
import { onWidgetRoute } from "../platform/widget-links";
import type { useAnimatedNavigate } from "./navigation";
import { paths } from "./routes";

/** Opens what a desktop widget was clicked on. `showAssignments` asks Lecture
 * Desk for the quarter's list. */
export function useWidgetRoutes(
  storeReady: boolean,
  navigate: ReturnType<typeof useAnimatedNavigate>,
  showAssignments: (request: number) => void,
) {
  const widgetNavigate = useRef(navigate);
  useEffect(() => {
    widgetNavigate.current = navigate;
  }, [navigate]);
  useEffect(() => {
    if (!storeReady) return;
    return onWidgetRoute((route) => {
      switch (route.kind) {
        case "course":
          void widgetNavigate.current(paths.lectures(route.courseId));
          break;
        case "exam":
          void widgetNavigate.current(paths.exam(route.key, route.term));
          break;
        case "assignment":
          if (route.courseId) {
            void widgetNavigate.current(
              paths.lectures(route.courseId, route.id),
            );
            break;
          }
          showAssignments(Date.now());
          void widgetNavigate.current(paths.lectures());
          break;
        case "assignments":
        case "unavailableAssignment":
          showAssignments(Date.now());
          void widgetNavigate.current(paths.lectures());
          break;
        case "sync":
          void widgetNavigate.current(paths.settings("accounts"));
          break;
        case "unavailableCourse":
        case "timetable":
          void widgetNavigate.current(paths.timetable());
          break;
      }
    });
  }, [storeReady]);
}
