import { listen } from "@tauri-apps/api/event";
import type {
  SchoolAuthProfile,
  SetupProgress,
  SetupStep,
} from "../generated/persistence";
import { desktopBridge } from "./native";
import { invoke } from "./native-error";

/** Hands over each step of the account form an agent asks for, one asked for
 * before this listened included. */
export function onAccountSetup(open: (step: SetupStep) => void) {
  if (!desktopBridge) return;
  let active = true;
  // Core hands a step over once, so a listener already gone must not ask.
  const take = async () => {
    if (!active) return;
    const step = await invoke<SetupStep | null>("take_account_setup");
    if (step) open(step);
  };
  const failed = (error: unknown) =>
    console.error("Account setup request failed", error);
  const listener = listen("account-setup", () => void take().catch(failed));
  void listener.then(take).catch(failed);
  return () => {
    active = false;
    void listener.then(
      (dispose) => dispose(),
      () => {},
    );
  };
}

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
