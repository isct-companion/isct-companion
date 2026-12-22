import {
  GROUP_LABELS,
  openGroups,
} from "../../components/assignments/AssignmentGroupList";
import { UiButton, cx } from "../../components/ui";
import { t } from "../../i18n";
import type { TaskView } from "../../platform/core-query";

/** The counts always shown, so the usual ones keep their place at zero. */
const FIXED = new Set(["past", "today", "tomorrow", "thisWeek"]);

/** How much is still to hand in and when, counted from Core's groups; the
 * card opens the full list. */
export function OpenWork({
  tasks,
  openAssignments,
}: {
  tasks: TaskView;
  openAssignments: () => void;
}) {
  return (
    <UiButton
      className="leadCard"
      data-today-section="assignments"
      onClick={openAssignments}
    >
      <span className="leadState">
        <span>{t("common.assignments")}</span>
        <span>{t("common.allAssignments")} ›</span>
      </span>
      <span className="workCounts">
        {openGroups(tasks.today)
          .filter(({ name, ids }) => ids.length > 0 || FIXED.has(name))
          .map(({ name, ids }) => (
            <span
              key={name}
              className={cx("workCount", name, !ids.length && "none")}
            >
              <b>{ids.length}</b>
              <small>
                {t(name === "past" ? "common.overdue" : GROUP_LABELS[name])}
              </small>
            </span>
          ))}
      </span>
    </UiButton>
  );
}
