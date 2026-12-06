import { t } from "../i18n";
import { getDesktopBridge } from "./desktop-bridge";

export type {
  FinderAction,
  FinderPage,
  FinderRowView,
} from "../generated/persistence";
import type {
  DeadlineCourseSearch,
  FinderPage,
} from "../generated/persistence";
import type { FinderRequest } from "./finder-contract";
export type { FinderRequest } from "./finder-contract";

export function finderQuery(request: FinderRequest): Promise<FinderPage> {
  const bridge = getDesktopBridge();
  if (!bridge)
    return Promise.reject(
      new Error(t("finderQuery.courseSearchRequiresTheNative")),
    );
  return bridge.finderQuery(request);
}

/** Core's course search for a deadline the person adds
 * (`DeadlineCourseSearch`); nothing without the native app. */
export function deadlineCourses(input: string): Promise<DeadlineCourseSearch> {
  const bridge = getDesktopBridge();
  return bridge
    ? bridge.deadlineCourses(input)
    : Promise.resolve({ own: [], catalog: [] });
}
