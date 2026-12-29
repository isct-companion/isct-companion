import { useState, type ReactNode } from "react";
import { t } from "../../i18n";
import { EmptyState } from "@mantine/core";
import { ListSection } from "../../components/ui";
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
  pastLabel,
  empty,
}: {
  groups: AssignmentGroups | undefined;
  assignments: ReadonlyMap<string, Assignment>;
  row: (assignment: Assignment) => ReactNode;
  /** Shown under a folded "Hidden" toggle. */
  hiddenRow: (assignment: Assignment) => ReactNode;
  matches?: (assignment: Assignment) => boolean;
  pastLabel: string;
  empty: string;
}) {
  const [showEarlier, setShowEarlier] = useState(false);
  const [showHidden, setShowHidden] = useState(false);
  const list = (ids: string[] | undefined) =>
    (ids ?? []).flatMap((id) => {
      const assignment = assignments.get(id);
      return assignment && matches(assignment) ? [assignment] : [];
    });
  const pinned = list(groups?.pinnedIds);
  // Core's calendar groups, nearest first.
  const upcoming = (
    [
      ["today", t("common.today"), groups?.dueTodayIds],
      ["tomorrow", t("common.tomorrow"), groups?.dueTomorrowIds],
      ["thisWeek", t("common.thisWeek"), groups?.dueThisWeekIds],
      ["nextWeek", t("common.nextWeek"), groups?.dueNextWeekIds],
      ["later", t("common.later"), groups?.laterIds],
    ] as const
  ).map(([name, label, ids]) => ({ name, label, items: list(ids) }));
  const undated = list(groups?.undatedIds);
  const past = list(groups?.pastRecentIds);
  const earlier = list(groups?.pastEarlierIds);
  const hidden = list(groups?.hiddenIds);
  const group = (name: string, label: string, items: Assignment[]) =>
    items.length > 0 && (
      <ListSection key={name} heading={`${label} · ${items.length}`}>
        {items.map(row)}
      </ListSection>
    );
  const nothing =
    !pinned.length &&
    upcoming.every(({ items }) => !items.length) &&
    !undated.length &&
    !past.length &&
    !earlier.length;
  return (
    <>
      {nothing && <EmptyState size="sm" description={empty} />}
      {group("pinned", t("common.pinned"), pinned)}
      {upcoming.map(({ name, label, items }) => group(name, label, items))}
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
      {hidden.length > 0 && (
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
