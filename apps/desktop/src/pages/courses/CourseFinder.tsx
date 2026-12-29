import { Eye, EyeOff, Plus, SearchX } from "lucide-react";
import { useVirtualizer } from "@tanstack/react-virtual";
import {
  Anchor,
  Badge,
  Box,
  Button,
  Center,
  Checkbox,
  CloseButton,
  EmptyState,
  Group,
  NavLink,
  Stack,
  Text,
} from "@mantine/core";
import { Skeleton } from "../../components/ui";
import { useEffect, useEffectEvent, useRef, type ReactNode } from "react";

import {
  clashText,
  clashesWithCourse,
  type FinderCourse,
} from "../../lib/course-query";
import type { TermId } from "../../lib/model";
import { creditText } from "../../lib/academic";
import type { FinderRowView } from "../../api/finder-query";
import type { CourseEligibility } from "../../generated/persistence";
import { runsFor } from "../../api/sync";
import { useSync } from "../../stores/sync";
import { heldText } from "../../features/sync/sync-text";
import i18n, { t } from "../../i18n";
import { FinderSearch, Found, scheduleText } from "./FinderSearch";
import type { Finder } from "./use-finder";
import { unavailable, useFinderSelection } from "./use-finder-selection";
import styles from "./courses.module.scss";

const ICON = { size: 14, "aria-hidden": true } as const;

function eligibilityLabel(eligibility: CourseEligibility | undefined) {
  switch (eligibility?.reason) {
    case "undergraduateFirstYearUpperLevel":
      return t("courses.notAvailableToRegularFirst");
    case "masterFirstSemesterHumanitiesUpperLevel":
      return t("courses.availableToMastersStudentsFrom");
    case "graduateCourseApprovalRequired":
      return t("courses.courseApprovalAfterTheResearch");
    case "leadershipWorkshopGradeRequired":
      return t("courses.aLeadershipWorkshopGradeOf");
    case "doctoralFirstSemesterGenerallyRestricted":
      return t("courses.generallyUnavailableDuringTheFirst");
    case "doctoralFirstSemesterRestricted":
      return t("courses.notAvailableDuringTheFirst");
    case "separateApplicationRequired":
      return t("courses.aSeparateCourseApplicationMust");
    case "ruleYearUnsupported":
      return t("courses.thisRuleIsNotYet");
    default:
      return undefined;
  }
}
const unavailableLabel = (row: FinderRowView) =>
  eligibilityLabel(row.eligibility) ?? t("courses.notAvailableForThisStudy");

/**
 * The quarter's courses, or the course search over them. Clicking a timetable
 * slot toggles a time condition through the shared `finder`.
 */
export function CourseFinder({
  year,
  term,
  enabled,
  activate,
  close,
  finder,
  add,
  undo,
  manual,
  roster,
  openCourse,
  activeId,
  readOnly = false,
}: {
  year: number;
  term: TermId;
  enabled: boolean;
  activate: () => void;
  /** Leaves the search for `roster`. */
  close: () => void;
  finder: Finder;
  add: (courses: FinderCourse[]) => Promise<unknown>;
  undo: (courses: FinderCourse[]) => Promise<unknown>;
  manual?: () => void;
  /** Shows a result's syllabus details (over the timetable). */
  openCourse?: (row: FinderRowView) => void;
  /** The result whose details are open. */
  activeId?: string;
  readOnly?: boolean;
  /** What the panel shows until a search opens: the quarter's courses. */
  roster: { summary: string; tools?: ReactNode; body: ReactNode };
}) {
  const quarter = term.slice(5);
  const selection = useFinderSelection(finder, add, undo);
  const {
    error,
    selected,
    clearSelected,
    mutating,
    lastAdded,
    placed,
    saving,
    toggle,
    chosen,
    chosenCredits,
    chosenClashes,
    addCourses,
    addSelected,
    undoLast,
  } = selection;
  const resultsRef = useRef<HTMLDivElement>(null);

  // Search is local only. Core's planner downloads the year's catalog from
  // Isct-Data (the finder's reference run of that year); the finder re-reads
  // it when it lands. It needs no school account.
  const sync = useSync();
  const catalogRuns = runsFor(sync, ["reference"], String(year));
  const held = catalogRuns.flatMap((run) => (run.held ? [run.held] : []))[0];
  const downloading = catalogRuns.some((run) => !run.failure && !run.held);
  // A closed search keeps its conditions and shows none of them.
  const view = enabled ? finder.page : undefined;
  const stored = view?.stored ?? 0;
  // Only an empty year waits on the download; a stored catalog stays usable
  // while Core renews it.
  const firstDownload = downloading && stored === 0;
  const duplicates = view?.duplicates ?? 0;
  const showUnavailable = finder.includeIneligible;
  const live = view?.live ?? "";
  const rows = finder.rows;
  const total = view?.total ?? 0;
  const virtualRows = useVirtualizer({
    count: rows.length,
    getScrollElement: () => resultsRef.current,
    estimateSize: () => 96,
    getItemKey: (index) => rows[index].course.id,
    overscan: 5,
    // React Activity may reveal the list during a lifecycle commit.
    useFlushSync: false,
  });
  const drawn = virtualRows.getVirtualItems();
  // The next page is asked for once the rows drawn (`overscan` past those
  // seen) reach the end. A button offers the same to keyboard users.
  const last = drawn.at(-1)?.index ?? -1;
  const { loadMore } = finder;
  const reachEnd = useEffectEvent(() => {
    if (last >= 0 && last === rows.length - 1) loadMore();
  });
  useEffect(() => reachEnd(), [last, rows.length, total, enabled]);
  const conditionsKey = JSON.stringify([
    year,
    term,
    finder.keys,
    showUnavailable,
  ]);
  useEffect(() => {
    resultsRef.current?.scrollTo?.({ top: 0 });
  }, [conditionsKey]);
  const filteredByText = live
    ? `· ${t("courses.finder.contains")} “${live}”`
    : "";

  return (
    <aside className={styles.courseFinder}>
      <Group component="header" variant="bar" wrap="nowrap">
        <Stack gap={0} flex={1} miw={0}>
          <Text fw={600}>
            {enabled ? t("courses.findCourses") : term.replace("-", " ")}
          </Text>
          <Text size="xs" c="muted" truncate>
            {!enabled
              ? roster.summary
              : firstDownload
                ? t("courses.downloadingTheYearCourseCatalog", { year })
                : view
                  ? t("courses.finder.catalogCount", { count: stored })
                  : t("common.loading")}
          </Text>
        </Stack>
        {enabled ? (
          <CloseButton aria-label={t("common.close")} onClick={close} />
        ) : (
          roster.tools
        )}
      </Group>

      <Box px="space6" pt="space4" pb="space2">
        <FinderSearch
          finder={finder}
          enabled={enabled}
          activate={activate}
          quarter={quarter}
          selection={selection}
        />
      </Box>

      {!enabled ? (
        roster.body
      ) : (
        <>
          <Group gap="space4" px="space6" pb="space3">
            {/* No count until Core has searched: "0 courses" would read as an
            empty catalog. */}
            {view && (
              <Text size="xs" c="muted">
                {t("courses.finder.countCourses", { count: total })}{" "}
                {filteredByText}
                {duplicates > 0 && ` · ${t("courses.finder.duplicatesMerged")}`}
              </Text>
            )}
            {(error || finder.error) && (
              <Text size="sm" c="danger" role="alert">
                {error || finder.error}
              </Text>
            )}
            {/* What to do about a course the list does not show. */}
            <Group gap={0} ms="auto">
              {(showUnavailable || Boolean(view?.ineligible)) && (
                <Button
                  size="compact-xs"
                  variant="subtle"
                  aria-pressed={showUnavailable}
                  leftSection={
                    showUnavailable ? <EyeOff {...ICON} /> : <Eye {...ICON} />
                  }
                  onClick={() => finder.showIneligible(!showUnavailable)}
                >
                  {showUnavailable
                    ? t("courses.hideUnavailableCourses")
                    : t("courses.showUnavailableCourses")}
                </Button>
              )}
              {manual && (
                <Button
                  size="compact-xs"
                  variant="subtle"
                  leftSection={<Plus {...ICON} />}
                  onClick={manual}
                >
                  {t("courses.addManually")}
                </Button>
              )}
            </Group>
          </Group>

          <div
            className={styles.finderResults}
            ref={resultsRef}
            aria-busy={firstDownload}
          >
            {!view && !error && <Skeleton count={6} />}
            {view && total === 0 && (
              <EmptyState
                icon={<SearchX />}
                description={
                  firstDownload
                    ? t("courses.downloadingTheYearCourseCatalog", { year })
                    : stored === 0 && held
                      ? heldText(held, i18n.language)
                      : stored === 0
                        ? t("courses.noYearCourseCatalogIs", { year })
                        : t("courses.finder.noMatchesInQuarter", { quarter })
                }
              />
            )}
            <Box pos="relative" h={virtualRows.getTotalSize()}>
              {drawn.map((virtualRow) => {
                const row = rows[virtualRow.index];
                const { course, matched } = row;
                const isPlaced = placed(row);
                const isSaving = saving(row);
                const blocked = unavailable(row);
                const eligibilityNote = eligibilityLabel(row.eligibility);
                const eligibilityUnknown =
                  row.eligibility?.status === "unknown" &&
                  Boolean(eligibilityNote);
                const rec = row.recommended;
                const clashes = isPlaced ? [] : row.clashes;
                const clash = clashText(clashes);
                return (
                  <Group
                    key={course.id}
                    data-index={virtualRow.index}
                    ref={virtualRows.measureElement}
                    pos="absolute"
                    top={0}
                    left={0}
                    w="100%"
                    gap="space3"
                    wrap="nowrap"
                    px="space6"
                    py="space1"
                    style={{ transform: `translateY(${virtualRow.start}px)` }}
                    className={styles.finderRow}
                  >
                    <Checkbox
                      id={`finder-${course.id}`}
                      aria-label={t("courses.select")}
                      checked={selected.has(course.id)}
                      disabled={isPlaced || blocked || readOnly}
                      title={blocked ? unavailableLabel(row) : undefined}
                      onChange={() => toggle(row)}
                    />
                    <NavLink
                      component="button"
                      type="button"
                      data-course-details
                      noWrap={false}
                      active={activeId === course.id}
                      opacity={isPlaced ? 0.6 : undefined}
                      label={<Found text={course.title} query={live} />}
                      description={
                        <>
                          <Text component="span" inherit ff="monospace" c="ink">
                            {course.code}
                          </Text>{" "}
                          · {scheduleText(course)} · {course.quarters.join(" ")}
                          {` · ${creditText(course.credits, t)}`}
                          {matched.length > 0 && (
                            <Text component="span" inherit c="accent">
                              {" "}
                              · {matched.join(" / ")}
                            </Text>
                          )}
                          {(rec ||
                            clashes.length > 0 ||
                            blocked ||
                            eligibilityUnknown) && (
                            <Group gap="space2" mt="space1" data-course-marks>
                              {rec && (
                                <Badge color="warn" data-recommended>
                                  {rec.group}
                                  {rec.mark === "required"
                                    ? " ◎"
                                    : rec.mark
                                      ? " ○"
                                      : ` ${t("syncStatus.source.kyomu")}`}
                                </Badge>
                              )}
                              {clashes.length > 0 && (
                                <Badge
                                  maw="100%"
                                  color={
                                    clashesWithCourse(clashes)
                                      ? "danger"
                                      : "warn"
                                  }
                                  title={clash}
                                >
                                  {clash}
                                </Badge>
                              )}
                              {blocked && (
                                <Badge
                                  maw="100%"
                                  color="danger"
                                  title={unavailableLabel(row)}
                                >
                                  {unavailableLabel(row)}
                                </Badge>
                              )}
                              {eligibilityUnknown && (
                                <Badge
                                  maw="100%"
                                  color="warn"
                                  title={eligibilityNote}
                                >
                                  {eligibilityNote}
                                </Badge>
                              )}
                            </Group>
                          )}
                        </>
                      }
                      onClick={() => openCourse?.(row)}
                    />
                    {isPlaced ? (
                      <Text
                        component="span"
                        size="xs"
                        flex="none"
                        c={isSaving ? "muted" : "ok"}
                        data-placed
                        aria-busy={isSaving}
                      >
                        {isSaving
                          ? t("courses.addedSaving")
                          : t("courses.added")}
                      </Text>
                    ) : (
                      <Button
                        data-add-course
                        size="compact-sm"
                        variant="outline"
                        disabled={readOnly || mutating || blocked}
                        title={blocked ? unavailableLabel(row) : undefined}
                        onClick={() => void addCourses([course])}
                      >
                        {t("common.add")}
                      </Button>
                    )}
                  </Group>
                );
              })}
            </Box>
            <Center>
              {rows.length < total && (
                <Button
                  variant="subtle"
                  my="space6"
                  onClick={() => finder.loadMore()}
                >
                  {t("courses.loadMoreCourses")}
                </Button>
              )}
            </Center>
          </div>

          <Group component="footer" variant="foot">
            <Text size="sm" c="muted" me="auto">
              {lastAdded ? (
                <>
                  {t("courses.addedCount", { count: lastAdded.length })} ·{" "}
                  <Anchor
                    component="button"
                    type="button"
                    disabled={mutating}
                    onClick={() => void undoLast()}
                  >
                    {t("common.undo")}
                  </Anchor>
                </>
              ) : chosen.length ? (
                `${chosen.length} ${t("courses.finder.countSelected")} · ${chosenCredits} ${t("common.creditsUnit")}${chosenClashes ? ` · ${chosenClashes} ${t("courses.finder.conflicts")}` : ""}`
              ) : (
                t("courses.nothingSelected")
              )}
            </Text>
            <Button
              variant="light"
              disabled={!chosen.length || mutating}
              onClick={clearSelected}
            >
              {t("common.clear")}
            </Button>
            <Button disabled={!chosen.length || mutating} onClick={addSelected}>
              {chosen.length
                ? t("courses.addCount", { count: chosen.length })
                : t("common.add")}
            </Button>
          </Group>
        </>
      )}
    </aside>
  );
}
