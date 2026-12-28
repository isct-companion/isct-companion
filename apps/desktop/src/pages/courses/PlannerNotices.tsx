import { Alert, ErrorBanner } from "../../components/ui";
import type { AdoptedDraft, YearPlan } from "../../generated/persistence";
import { t } from "../../i18n";
import { TrialNotice } from "./TrialNotice";

/** Planner notices above the timetable: trial syllabus updates, an unreadable
 * year plan, and unreadable draft plans. */
export function PlannerNotices({
  trials,
  busy,
  adopt,
  yearPlanError,
  retryYearPlan,
  unreadableCount,
}: {
  trials?: YearPlan["trials"];
  busy: boolean;
  adopt?: (drafts: AdoptedDraft[]) => void;
  yearPlanError?: string | null;
  retryYearPlan?: () => void;
  unreadableCount: number;
}) {
  return (
    <>
      <TrialNotice trials={trials} busy={busy} adopt={adopt} />
      {yearPlanError && (
        <ErrorBanner onRetry={retryYearPlan} className="plannerNotice">
          {t("courses.yearPlanUnread", { reason: yearPlanError })}
        </ErrorBanner>
      )}
      {unreadableCount > 0 && (
        <Alert tone="warn" role="status" className="plannerNotice">
          {t("courses.unreadablePlans", { count: unreadableCount })}
        </Alert>
      )}
    </>
  );
}
