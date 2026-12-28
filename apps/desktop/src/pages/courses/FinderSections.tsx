import { errorText } from "../../lib/error-text";
import { SearchX } from "lucide-react";
import type { Virtualizer } from "@tanstack/react-virtual";
import {
  cx,
  Menu,
  EmptyState,
  Chip,
  Skeleton,
  Tooltip,
  UiButton,
} from "../../components/ui";
import { useEffect, useRef, useState, type RefObject } from "react";
import type { Factor } from "../../lib/course-query";
import type { TermId } from "../../lib/model";
import type {
  FinderLevels,
  FinderRowView,
  StandingCount,
} from "../../platform/finder-query";
import { heldText } from "../../lib/sync-text";
import { workspaceActions } from "../../store/workspace";
import i18n, { t } from "../../i18n";
import { termLabel } from "../../lib/academic";
import type { Finder } from "./useFinder";
import type { FinderSelection } from "./useFinderSelection";
import type { ResultCursor } from "./useResultCursor";
import { FinderResultRow, STANDING } from "./FinderParts";

/** The search's quarter, how much of the year's catalog it holds, and the
 * tools that widen or narrow it. */
export function FinderHeader({
  year,
  term,
  summary,
  enabled,
  finder,
  factors,
  firstDownload,
  manual,
  onError,
}: {
  year: number;
  term: TermId;
  summary?: string;
  enabled: boolean;
  finder: Finder;
  /** The conditions shown as pills. */
  factors: Factor[];
  firstDownload: boolean;
  manual?: () => void;
  onError: (message: string) => void;
}) {
  const view = finder.page;
  const showUnavailable = finder.includeIneligible;
  // The department pills: "Other departments" turns them into exclusions,
  // so the same slot shows what the rest of the school teaches then.
  const departments = factors
    .flatMap((f) => f.alts)
    .filter((c) => c.type === "dept");
  const otherDepartments = () => {
    const flip = new Map(
      departments.map((c) => [
        c.key,
        c.exclude ? c.key.replace(/^!/, "") : `!${c.key}`,
      ]),
    );
    finder.replace((current) => current.map((key) => flip.get(key) ?? key));
  };
  // The level buttons move when clicked; once Core's page reads the stored
  // setting, the page says which levels the list keeps to.
  const [clickedLevels, setClickedLevels] = useState<FinderLevels | null>(null);
  if (clickedLevels !== null && view?.levels === clickedLevels)
    setClickedLevels(null);
  const levels = clickedLevels ?? view?.levels ?? "all";
  const chooseLevels = (chosen: string[]) => {
    // One of the two stays chosen: both is every level.
    if (!chosen.length) return;
    const next: FinderLevels =
      chosen.length > 1 ? "all" : (chosen[0] as FinderLevels);
    setClickedLevels(next);
    workspaceActions
      .setSettings({ finderLevels: next === "all" ? null : next })
      .catch((reason: unknown) => {
        setClickedLevels(null);
        onError(errorText(reason));
      });
  };
  return (
    <header>
      <div className="finderTitle">
        <b>
          {termLabel(term)}
          {summary && <small> · {summary}</small>}
        </b>
        {enabled && (
          <span>
            {firstDownload
              ? t("courses.downloadingTheYearCourseCatalog", { year })
              : view
                ? t("courses.finder.catalogCount", { count: view.stored })
                : t("common.loading")}
          </span>
        )}
      </div>
      <div className="courseListTools">
        {(showUnavailable || Boolean(view?.ineligible)) && (
          <UiButton
            type="button"
            aria-pressed={showUnavailable}
            onClick={() => finder.showIneligible(!showUnavailable)}
          >
            {showUnavailable
              ? t("courses.hideUnavailableCourses")
              : t("courses.showUnavailableCourses")}
          </UiButton>
        )}
        <Tooltip label={t("courses.finder.levels.hint")}>
          <span
            className="finderLevels"
            role="group"
            aria-label={t("courses.finder.levels")}
          >
            <Chip.Group
              value={levels === "all" ? ["lower", "upper"] : [levels]}
              onChange={chooseLevels}
            >
              <Chip value="lower">{t("courses.finder.levels.lower")}</Chip>
              <Chip value="upper">{t("courses.finder.levels.upper")}</Chip>
            </Chip.Group>
          </span>
        </Tooltip>
        {departments.length > 0 && (
          <UiButton
            type="button"
            aria-pressed={departments[0]!.exclude}
            onClick={otherDepartments}
          >
            {departments[0]!.exclude
              ? t("courses.finder.ownDepartment")
              : t("courses.finder.otherDepartments")}
          </UiButton>
        )}
        {manual && (
          <UiButton type="button" onClick={manual}>
            {t("courses.manual")}
          </UiButton>
        )}
      </div>
    </header>
  );
}

/** The results, grouped by how they stand, mounted a screenful at a time. */
export function FinderResultList({
  year,
  enabled,
  finder,
  selection,
  virtualRows,
  resultsRef,
  cursor,
  firstDownload,
  held,
  activeId,
  readOnly,
  openCourse,
  onRowMouseDown,
  onClick,
}: {
  year: number;
  enabled: boolean;
  finder: Finder;
  selection: FinderSelection;
  virtualRows: Virtualizer<HTMLDivElement, Element>;
  resultsRef: RefObject<HTMLDivElement | null>;
  cursor: ResultCursor;
  firstDownload: boolean;
  /** Why the year's catalog is held back, while it is. */
  held?: Parameters<typeof heldText>[0];
  activeId?: string;
  readOnly: boolean;
  openCourse?: (row: FinderRowView) => void;
  /** A press on a row: the box keeps the keys. */
  onRowMouseDown: (event: React.MouseEvent) => void;
  onClick: () => void;
}) {
  const view = finder.page;
  const rows = finder.rows;
  const total = view?.total ?? 0;
  const stored = view?.stored ?? 0;
  const live = view?.live ?? "";
  const at = cursor.at;
  const { selected, placed, saving, mutating, waiting, toggle, addCourses } =
    selection;
  const standingOf = (row: FinderRowView) =>
    view?.standings.find((item) => item.standing === row.standing);
  const groupHeading = (group: StandingCount) => (
    <div className="finderGroup">
      {t(STANDING[group.standing])} <small>{group.count}</small>
    </div>
  );
  // Once the list is scrolled, the group of its first visible row keeps its
  // heading over the rows; the list re-renders when that row changes. A
  // heading inside one virtual row could stick only within that row, and
  // slid down over the row under it.
  const topRow = virtualRows.scrollOffset
    ? rows[virtualRows.range?.startIndex ?? -1]
    : undefined;
  const pinned = topRow && standingOf(topRow);
  // IntersectionObserver follows the scroll container. A button exposes the
  // same action to keyboard users.
  const sentinel = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!sentinel.current || typeof IntersectionObserver === "undefined")
      return;
    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((entry) => entry.isIntersecting)) finder.loadMore();
      },
      { root: resultsRef.current, rootMargin: "240px" },
    );
    observer.observe(sentinel.current);
    return () => observer.disconnect();
  }, [rows.length, total]); // eslint-disable-line react-hooks/exhaustive-deps
  return (
    <div
      className={cx("finderResults", finder.stale && "stale")}
      id="course-finder-results"
      ref={resultsRef}
      aria-busy={firstDownload || finder.stale}
      onClick={onClick}
      // A result's cells never hold the focus: the box keeps the keys, so
      // the arrows go on from it after a click.
      onMouseDown={(event) => {
        if (!(event.target as HTMLElement).closest(".finderRow")) return;
        event.preventDefault();
        onRowMouseDown(event);
      }}
    >
      {enabled && !view && !selection.error && <Skeleton count={6} />}
      {view && total === 0 && (
        <EmptyState icon={SearchX}>
          {firstDownload
            ? t("courses.downloadingTheYearCourseCatalog", { year })
            : stored === 0 && held
              ? heldText(held, i18n.language)
              : stored === 0
                ? t("courses.noYearCourseCatalogIs", { year })
                : t("courses.noMatchingCoursesRemoveA")}
        </EmptyState>
      )}
      {pinned && (
        <div className="finderPinned" aria-hidden>
          {groupHeading(pinned)}
        </div>
      )}
      <div style={{ height: virtualRows.getTotalSize(), position: "relative" }}>
        {virtualRows.getVirtualItems().map((virtualRow) => {
          const row = rows[virtualRow.index];
          const { course } = row;
          // Core lists the rows by how they stand; each group opens with
          // its name and count.
          const group =
            rows[virtualRow.index - 1]?.standing !== row.standing
              ? standingOf(row)
              : undefined;
          return (
            <div
              key={course.id}
              data-index={virtualRow.index}
              ref={virtualRows.measureElement}
              style={{
                position: "absolute",
                top: 0,
                left: 0,
                width: "100%",
                transform: `translateY(${virtualRow.start}px)`,
              }}
              className={cx("finderRowSlot", group && "grouped")}
            >
              {group && groupHeading(group)}
              <FinderResultRow
                row={row}
                year={year}
                live={live}
                active={activeId === course.id}
                selected={selected.has(course.id)}
                placed={placed(row)}
                saving={saving(row)}
                disabled={readOnly || waiting}
                busy={mutating}
                toggle={() => toggle(row)}
                open={() => openCourse?.(row)}
                add={() => void addCourses([row])}
                cursor={at?.index === virtualRow.index ? at.column : undefined}
              />
            </div>
          );
        })}
      </div>
      <div ref={sentinel} className="finderLoadMore">
        {rows.length < total && (
          <UiButton className="textButton" onClick={() => finder.loadMore()}>
            {t("courses.loadMoreCourses")}
          </UiButton>
        )}
      </div>
    </div>
  );
}

/** What is picked, and where an add of it goes. An add is taken back from
 * its notice, as every plan edit is. */
export function FinderFooter({
  year,
  term,
  years,
  targetYear,
  setTargetYear,
  selection,
}: {
  year: number;
  term: TermId;
  /** The years of study an add can go to; the one on screen when empty. */
  years: number[];
  targetYear: number;
  setTargetYear: (year: number) => void;
  selection: FinderSelection;
}) {
  const {
    selected,
    outdated,
    waiting,
    chosen,
    chosenCredits,
    chosenClashes,
    mutating,
    clearSelected,
    addSelected,
  } = selection;
  return (
    <footer className="finderFoot">
      <span>
        {chosen.length
          ? `${chosen.length} ${t("courses.finder.countSelected")} · ${chosenCredits} ${t("common.creditsUnit")}${chosenClashes ? ` · ${chosenClashes} ${t("courses.finder.conflicts")}` : ""}`
          : t("courses.nothingSelected")}
        {outdated.length > 0 &&
          ` · ${t("courses.finder.pickAgain", {
            codes: outdated.map((row) => row.course.code).join(", "),
          })}`}
      </span>
      <UiButton
        type="button"
        className="button"
        disabled={!selected.size || mutating}
        onClick={clearSelected}
      >
        {t("common.clear")}
      </UiButton>
      {years.length > 1 && (
        <Menu position="top-end">
          <Menu.Target>
            <UiButton
              type="button"
              className="button"
              title={t("courses.finder.targetYear")}
              disabled={mutating}
            >
              {t("courses.finder.addTo", { year: targetYear })}
            </UiButton>
          </Menu.Target>
          <Menu.Dropdown>
            {years.map((item) => (
              <Menu.Item
                key={item}
                aria-current={item === targetYear || undefined}
                onClick={() => setTargetYear(item)}
              >
                {item}
                {item === year ? ` · ${termLabel(term)}` : ""}
              </Menu.Item>
            ))}
          </Menu.Dropdown>
        </Menu>
      )}
      <UiButton
        type="button"
        className="button primary"
        disabled={!chosen.length || mutating || waiting}
        title={
          targetYear !== year
            ? t("courses.finder.otherYearNote", { year })
            : undefined
        }
        onClick={addSelected}
      >
        {chosen.length
          ? t("courses.addCount", { count: chosen.length })
          : t("common.add")}
      </UiButton>
    </footer>
  );
}
