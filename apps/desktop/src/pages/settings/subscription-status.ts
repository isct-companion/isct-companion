import { useScheduleQuery } from "../../platform/core-query";

export type { SubscriptionView } from "../../platform/core-query";
export const useSubscriptionViews = () =>
  useScheduleQuery({ kind: "subscriptionViews" });
