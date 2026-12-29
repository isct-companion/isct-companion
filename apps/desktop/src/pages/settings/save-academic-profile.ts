import { scheduleQuery } from "@app/api/core-query";
import type { AcademicProfile } from "@app/lib/model";
import { workspaceActions } from "@app/stores/workspace";

/** Saves the profile once Core has checked it. Core stores only the fields
 * changed from `shown`, and refuses one changed elsewhere since. */
export async function saveAcademicProfile(
  shown: AcademicProfile,
  edited: AcademicProfile,
) {
  const profile = await scheduleQuery({
    kind: "validateAcademicProfile",
    profile: edited,
  });
  await workspaceActions.editAcademicProfile(shown, profile);
}
