import type { Subscription } from "../../lib/model";
import { useScheduleQuery } from "../../platform/core-query";

/** A subscription's year, switch and addresses; how its file was read is
 * the sync snapshot's `references` status. */
export type SubscriptionView = {
  year?: number | null;
  enabled: boolean;
  url: string;
  dataUrl?: string | null;
};
export function useSubscriptionViews() {
  return useScheduleQuery<Record<Subscription["kind"], SubscriptionView>>({
    kind: "subscriptionViews",
  });
}
