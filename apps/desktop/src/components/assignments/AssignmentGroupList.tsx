import { useState, type ReactNode } from "react";
import { t, type MessageKey } from "../../i18n";
import { EmptyState, FoldToggle, MoreToggle } from "../ui";
import type { Assignment } from "../../lib/model";
import type { AssignmentGroups } from "../../generated/persistence";

/** Core's open groups in the order every list shows them: what is overdue,
 * what is pinned, then the nearest deadline first. */
export const openGroups = (groups: AssignmentGroups | undefined) =>
  (
    [
      ["past", groups?.pastRecentIds],
      ["pinned", groups?.pinnedIds],
      ["today", groups?.dueTodayIds],
      ["tomorrow", groups?.dueTomorrowIds],
      ["thisWeek", groups?.dueThisWeekIds],
      ["nextWeek", groups?.dueNextWeekIds],
      ["later", groups?.laterIds],
      ["undated", groups?.undatedIds],
    ] as const
  ).map(([name, ids]) => ({ name, ids: ids ?? [] }));

export const GROUP_LABELS = {
  past: "lectures.pastDeadline",
  pinned: "common.pinned",
  today: "common.today",
  tomorrow: "common.tomorrow",
  thisWeek: "common.thisWeek",
  nextWeek: "common.nextWeek",
  later: "common.later",
  undated: "common.noDeadline",
} as const satisfies Record<
  ReturnType<typeof openGroups>[number]["name"],
  MessageKey
>;

/**
 * Core's assignment groups, open work first. The page supplies the row; older
 * past work, handed-in work and hidden work stay folded until asked.
 */
export function AssignmentGroupList({
  groups,
  assignments,
  row,
  hiddenRow,
  completed,
  matches,
  empty,
}: {
  groups: AssignmentGroups | undefined;
  assignments: ReadonlyMap<string, Assignment>;
  row: (assignment: Assignment) => ReactNode;
  /** Shown under a folded "Hidden" toggle when given. */
  hiddenRow?: (assignment: Assignment) => ReactNode;
  completed: (assignment: Assignment) => boolean;
  /** A search: only these rows, completed ones in the open. */
  matches?: (assignment: Assignment) => boolean;
  empty: string;
}) {
  const [showEarlier, setShowEarlier] = useState(false);
  const [showCompleted, setShowCompleted] = useState(false);
  const [showHidden, setShowHidden] = useState(false);
  const list = (ids: readonly string[]) =>
    ids.flatMap((id) => {
      const assignment = assignments.get(id);
      return assignment && (!matches || matches(assignment))
        ? [assignment]
        : [];
    });
  const isOpen = (assignment: Assignment) => !completed(assignment);
  const all = openGroups(groups).map(({ name, ids }) => ({
    name,
    items: list(ids),
  }));
  const allEarlier = list(groups?.pastEarlierIds ?? []);
  const open = all.map(({ name, items }) => ({
    name,
    items: items.filter(isOpen),
  }));
  const earlier = allEarlier.filter(isOpen);
  const done = [...all.flatMap(({ items }) => items), ...allEarlier].filter(
    completed,
  );
  const hidden = hiddenRow ? list(groups?.hiddenIds ?? []) : [];
  const nothing =
    !done.length && !earlier.length && open.every(({ items }) => !items.length);
  return (
    <>
      {nothing && <EmptyState compact>{empty}</EmptyState>}
      {open.map(
        ({ name, items }) =>
          items.length > 0 && (
            <div className={`dueGroup ${name}`} key={name}>
              <small>
                {t(GROUP_LABELS[name])} · {items.length}
              </small>
              {items.map(row)}
            </div>
          ),
      )}
      {earlier.length > 0 && (
        <div className="dueGroup earlier">
          <MoreToggle
            open={showEarlier}
            count={earlier.length}
            label={t("assignments.showCountEarlier", {
              count: earlier.length,
            })}
            onToggle={() => setShowEarlier((value) => !value)}
          />
          {showEarlier && earlier.map(row)}
        </div>
      )}
      {done.length > 0 && (
        <div className="dueGroup completed">
          <FoldToggle
            open={showCompleted || Boolean(matches)}
            onToggle={() => setShowCompleted((value) => !value)}
          >
            {t("assignments.completed")} · {done.length}
          </FoldToggle>
          {(showCompleted || matches) && done.map(row)}
        </div>
      )}
      {hidden.length > 0 && hiddenRow && (
        <div className="dueGroup hidden">
          <FoldToggle
            open={showHidden}
            onToggle={() => setShowHidden((value) => !value)}
          >
            {t("assignments.hiddenAssignments")} · {hidden.length}
          </FoldToggle>
          {showHidden && hidden.map(hiddenRow)}
        </div>
      )}
    </>
  );
}
