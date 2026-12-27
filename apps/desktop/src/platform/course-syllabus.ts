import type { CourseSyllabus } from "../generated/persistence";
import { getDesktopBridge } from "./desktop-bridge";
import type { ViewAnswer } from "./view-query";

/** Core's structured syllabus behind a syllabus link, or why there is none. No
 * commit changes it: Core checks for a newer one itself when
 * it is asked. */
export async function courseSyllabus(
  url: string,
): Promise<ViewAnswer<CourseSyllabus>> {
  const value = (await getDesktopBridge()?.courseSyllabus(url)) ?? {
    kind: "schoolPage" as const,
  };
  return { value, reads: [], seq: 0 };
}
