import { useEffect, useEffectEvent, useState } from "react";
import type { SetupStep } from "../generated/persistence";
import { onAccountSetup } from "../platform/account-setup";
import type { useAnimatedNavigate } from "./navigation";
import { paths } from "./routes";

/** The step of the account form an agent asked for, until the form took it.
 * Settings opens at the accounts for it. */
export function useAccountSetup(
  storeReady: boolean,
  navigate: ReturnType<typeof useAnimatedNavigate>,
) {
  const [step, setStep] = useState<SetupStep>();
  const open = useEffectEvent((next: SetupStep) => {
    setStep(next);
    void navigate(paths.settings("accounts"));
  });
  useEffect(() => {
    if (!storeReady) return;
    return onAccountSetup(open);
  }, [storeReady]);
  return { step, taken: () => setStep(undefined) };
}
