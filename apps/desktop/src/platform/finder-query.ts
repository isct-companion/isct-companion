import { t } from "../i18n";
import { getDesktopBridge } from "./desktop-bridge";
import { useViewQuery } from "./view-query";

export type {
  FinderAction,
  FinderPage,
  FinderRowView,
} from "../generated/persistence";
import type {
  FinderDepartment,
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

/** The syllabus departments of `term`'s year, named in the content
 * language, as the course finder lists them; none until `term` is known. */
export function useFinderDepartments(
  term: string | undefined,
): FinderDepartment[] {
  return (
    useViewQuery<FinderDepartment[]>(
      ["finderDepartments", term],
      async () => {
        const page = await finderQuery({
          year: Number(term!.slice(0, 4)),
          term: term!,
          limit: 0,
        });
        return {
          value: page.context.departments,
          reads: page.reads,
          seq: page.seq,
        };
      },
      term !== undefined,
    ).value ?? []
  );
}
