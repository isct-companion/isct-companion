import { Alert, Button } from "../../components/ui";
import { termQuarter, termYear } from "../../lib/academic";
import type { AdoptedDraft, YearPlan } from "../../generated/persistence";
import { t } from "../../i18n";

/** The reminder that the year's own syllabus is out for some of its trial
 * drafts: how many match it and how many need changing, and the matching
 * ones made regular drafts in one step. Nothing changes until the person
 * asks; those that need changing keep their mark until they are changed. */
export function TrialNotice({
  trials,
  busy,
  adopt,
}: {
  trials?: YearPlan["trials"];
  busy: boolean;
  /** Absent when the plan cannot be changed here. */
  adopt?: (drafts: AdoptedDraft[]) => void;
}) {
  const checked = Object.entries(trials ?? {}).flatMap(([courseId, trial]) =>
    trial && trial.check.kind !== "unpublished" ? [{ courseId, trial }] : [],
  );
  const first = checked[0];
  if (!first) return null;
  const matching = checked.flatMap(({ courseId, trial }) =>
    trial.check.kind === "matches"
      ? [{ courseId, offeringId: trial.check.class.id }]
      : [],
  );
  const changes = checked.filter(({ trial }) => trial.needsChange).length;
  const quarters = [
    ...new Set(checked.map(({ trial }) => termQuarter(trial.termId))),
  ].sort();
  return (
    <Alert
      tone="warn"
      role="status"
      className="plannerNotice"
      title={t("courses.trial.notice", {
        year: termYear(first.trial.termId),
        quarters: quarters.join(" / "),
      })}
      end={
        adopt &&
        matching.length > 0 && (
          <Button
            size="xs"
            variant="light"
            disabled={busy}
            onClick={() => adopt(matching)}
          >
            {t("courses.trial.adoptAll", { count: matching.length })}
          </Button>
        )
      }
    >
      <div>
        {t("courses.trial.noticeCounts", {
          matches: matching.length,
          changes,
        })}
      </div>
      {changes > 0 && <small>{t("courses.trial.noticeHint")}</small>}
      <small>{t("courses.trial.personalOnly")}</small>
    </Alert>
  );
}
