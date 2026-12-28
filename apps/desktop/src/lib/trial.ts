import type { TrialDraft } from "../generated/persistence";
import { termYear } from "./academic";
import { t, type MessageKey } from "../i18n";

const CHECK_TEXT: Record<TrialDraft["check"]["kind"], MessageKey> = {
  unpublished: "courses.plannedFromSyllabus",
  matches: "courses.trial.matches",
  changed: "courses.trial.changed",
  planned: "courses.trial.planned",
  unclear: "courses.trial.unclear",
  classGone: "courses.trial.classGone",
  notOffered: "courses.trial.notOffered",
};

/** How a trial draft stands, in one sentence: the year it was planned from
 * while its quarter's syllabus is not out, else how it compares. */
export const trialText = (trial: TrialDraft) =>
  t(CHECK_TEXT[trial.check.kind], {
    year:
      trial.check.kind === "unpublished"
        ? trial.sourceYear
        : termYear(trial.termId),
  });
