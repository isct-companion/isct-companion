import { useScheduleQuery } from '@app/api/core-query'

export const useSubscriptionViews = () => useScheduleQuery({ kind: 'subscriptionViews' })
