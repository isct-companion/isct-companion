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
  const take = async () => {
    const step = await invoke<SetupStep | null>("take_account_setup");
    if (step && active) open(step);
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

/** Facts about an account's form for the agent that helps: never a value. */
export function reportAccountSetup(
  profile: SchoolAuthProfile,
  progress: SetupProgress,
) {
  void invoke("report_account_setup", { profile, progress }).catch((error) =>
    console.error("Account setup progress was not kept", error),
  );
}
