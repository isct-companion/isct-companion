import { useState, type ReactNode } from "react";
import { t } from "../../i18n";
import { EmptyState } from "@mantine/core";
import { ListSection, MoreToggle } from "../../components/ui";
import type { Assignment } from "../../lib/model";
import type { AssignmentGroups } from "../../generated/persistence";

/**
 * Core's assignment groups in their fixed order. Pages supply the row; older
 * past work and hidden work stay folded until asked.
 */
export function AssignmentGroupList({
  groups,
  assignments,
  row,
  hiddenRow,
  matches = () => true,
  upcomingLimit,
  pastLabel,
  empty,
}: {
  groups: AssignmentGroups | undefined;
  assignments: ReadonlyMap<string, Assignment>;
  row: (assignment: Assignment) => ReactNode;
  /** Shown under a folded "Hidden" toggle when given. */
  hiddenRow?: (assignment: Assignment) => ReactNode;
  matches?: (assignment: Assignment) => boolean;
  /** Upcoming rows, counted across the calendar groups, shown before "+N more". */
  upcomingLimit?: number;
  pastLabel: string;
  empty: string;
}) {
  const [allUpcoming, setAllUpcoming] = useState(false);
  const [showEarlier, setShowEarlier] = useState(false);
  const [showHidden, setShowHidden] = useState(false);
  const list = (ids: string[] | undefined) =>
    (ids ?? []).flatMap((id) => {
      const assignment = assignments.get(id);
      return assignment && matches(assignment) ? [assignment] : [];
    });
  const pinned = list(groups?.pinnedIds);
  // Core's calendar groups, nearest first. A limit folds the furthest rows.
  let budget =
    upcomingLimit !== undefined && !allUpcoming ? upcomingLimit : Infinity;
  const upcoming = (
    [
      ["today", t("common.today"), groups?.dueTodayIds],
      ["tomorrow", t("common.tomorrow"), groups?.dueTomorrowIds],
      ["thisWeek", t("common.thisWeek"), groups?.dueThisWeekIds],
      ["nextWeek", t("common.nextWeek"), groups?.dueNextWeekIds],
      ["later", t("common.later"), groups?.laterIds],
    ] as const
  ).map(([name, label, ids]) => {
    const items = list(ids);
    const shown = items.slice(0, Math.max(0, budget));
    budget -= items.length;
    return { name, label, items, shown };
  });
  const upcomingCount = upcoming.reduce(
    (count, { items }) => count + items.length,
    0,
  );
  const folded = upcoming.reduce(
    (count, { items, shown }) => count + items.length - shown.length,
    0,
  );
  const lastShown = [...upcoming]
    .reverse()
    .find(({ shown }) => shown.length > 0)?.name;
  const undated = list(groups?.undatedIds);
  const past = list(groups?.pastRecentIds);
  const earlier = list(groups?.pastEarlierIds);
  const hidden = hiddenRow ? list(groups?.hiddenIds) : [];
  const group = (
    name: string,
    label: string,
    items: Assignment[],
    shown: Assignment[] = items,
    extra?: ReactNode,
  ) =>
    shown.length > 0 && (
      <ListSection key={name} heading={`${label} · ${items.length}`}>
        {shown.map(row)}
        {extra}
      </ListSection>
    );
  const moreToggle = (folded > 0 || allUpcoming) && (
    <MoreToggle
      open={allUpcoming}
      count={folded}
      onToggle={() => setAllUpcoming((value) => !value)}
    />
  );
  const nothing =
    !pinned.length &&
    !upcomingCount &&
    !undated.length &&
    !past.length &&
    !earlier.length;
  return (
    <>
      {nothing && <EmptyState size="sm" description={empty} />}
      {group("pinned", t("common.pinned"), pinned)}
      {upcoming.map(({ name, label, items, shown }) =>
        group(
          name,
          label,
          items,
          shown,
          name === lastShown ? moreToggle : undefined,
        ),
      )}
      {group("undated", t("common.noDeadline"), undated)}
      {group("past", pastLabel, past)}
      {earlier.length > 0 && (
        <ListSection
          heading={
            showEarlier
              ? t("common.showLess")
              : t("assignments.showCountEarlier", { count: earlier.length })
          }
          open={showEarlier}
          onToggle={() => setShowEarlier((value) => !value)}
        >
          {earlier.map(row)}
        </ListSection>
      )}
      {hidden.length > 0 && hiddenRow && (
        <ListSection
          heading={`${t("assignments.hiddenAssignments")} · ${hidden.length}`}
          open={showHidden}
          onToggle={() => setShowHidden((value) => !value)}
        >
          {hidden.map(hiddenRow)}
        </ListSection>
      )}
    </>
  );
}
