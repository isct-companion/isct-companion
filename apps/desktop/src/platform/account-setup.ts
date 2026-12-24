import type {
  SchoolAuthProfile,
  SetupProgress,
} from "../generated/persistence";
import { invoke } from "./native-error";

/** The account form left the screen for good, and its drafts with it. */
export function forgetAccountSetup() {
  const empty: SetupProgress = {
    username: false,
    password: false,
    otp: "empty",
    matrix: { stage: "idle", cells: 0, unsure: [] },
  };
  reportAccountSetup("science", empty);
  reportAccountSetup("tokyo-tech", empty);
}

/** Facts about an account's form for the agent that helps: never a value. */
export function reportAccountSetup(
  profile: SchoolAuthProfile,
  progress: SetupProgress,
) {
  void invoke("report_account_setup", { profile, progress }).catch((error) =>
    console.error("Account setup progress was not kept", error),
  );
}
