import type { Subscription } from "../../lib/model";
import { useScheduleQuery } from "../../platform/core-query";

/** A subscription's year, switch and the file it was last read from; how
 * that read went is the sync snapshot's `references` status. */
export type SubscriptionView = {
  year?: number | null;
  enabled: boolean;
  dataUrl?: string | null;
};
export function useSubscriptionViews() {
  return useScheduleQuery<Record<Subscription["kind"], SubscriptionView>>({
    kind: "subscriptionViews",
  });
}
