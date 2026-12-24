import { useEffect, useEffectEvent, useState } from "react";
import type { Presentation, WidgetRoute } from "../generated/persistence";
import type { AccountStep } from "../pages/settings/SchoolAccounts";
import { onPresentation } from "../platform/presentation";
import type { useAnimatedNavigate } from "./navigation";
import { paths } from "./routes";

/** Shows what the app is asked to show from outside its window: what a widget
 * was clicked on, or a place an agent opens for the person. `showAssignments`
 * asks Lecture Desk for the quarter's list. Answers the step the account form
 * is to open, until it did. */
export function usePresentations(
  storeReady: boolean,
  navigate: ReturnType<typeof useAnimatedNavigate>,
  showAssignments: (request: number) => void,
) {
  const [step, setStep] = useState<AccountStep>();
  const openAccount = (next: AccountStep) => {
    setStep(next);
    void navigate(paths.settings("accounts"));
  };
  const openWidget = (route: WidgetRoute) => {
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
  };
  const show = useEffectEvent((presentation: Presentation) => {
    switch (presentation.kind) {
      case "widget":
        openWidget(presentation.route);
        break;
      case "accountStep":
        openAccount(presentation.step);
        break;
      case "otpReset":
        openAccount("otp-reset");
        break;
    }
  });
  useEffect(() => {
    if (!storeReady) return;
    return onPresentation(show);
  }, [storeReady]);
  return { step, taken: () => setStep(undefined) };
}
