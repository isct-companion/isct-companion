import { schoolSessions } from "../../platform/school-session";

/** Calls `retry` when the LMS account turns `normal` again: a sign-in
 * finished, or what stood in its way was cleared. */
export function onSignedIn(retry: () => void) {
  const signedIn = () => schoolSessions.get("science")?.state === "normal";
  let before = signedIn();
  return schoolSessions.subscribe(() => {
    const now = signedIn();
    if (now && !before) retry();
    before = now;
  });
}
