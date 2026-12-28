import { useScheduleQuery } from "../../api/core-query";

export type { SubscriptionView } from "../../api/core-query";
export const useSubscriptionViews = () =>
  useScheduleQuery({ kind: "subscriptionViews" });
