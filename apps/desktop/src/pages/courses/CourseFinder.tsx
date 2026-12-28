import { errorText } from "../../lib/error-text";
import { Check, ChevronRight, Eye, EyeOff, Plus, SearchX } from "lucide-react";
import { useVirtualizer } from "@tanstack/react-virtual";
import {
  Button,
  Checkbox,
  CloseButton,
  Combobox,
  EmptyState,
  Pill,
  PillsInput,
  UnstyledButton,
  useCombobox,
  Group,
  Stack,
} from "@mantine/core";
import { RemovablePill, Skeleton } from "../../components/ui";
import { Fragment, useEffect, useRef, useState, type ReactNode } from "react";

import {
  DAYS,
  LOCAL_TYPES,
  clashText,
  clashesWithCourse,
  type Condition,
  type FinderCourse,
  type Suggestion,
} from "../../lib/course-query";
import type { TermId } from "../../lib/model";
import { creditText } from "../../lib/academic";
import type { FinderRowView } from "../../api/finder-query";
import type { CourseEligibility } from "../../generated/persistence";
import { runsFor } from "../../api/sync";
import { useSync } from "../../stores/sync";
import { heldText } from "../../features/sync/sync-text";
import i18n, { t, type MessageKey } from "../../i18n";
import type { Finder } from "./use-finder";
import { unavailable, useFinderSelection } from "./use-finder-selection";
import styles from "./courses.module.scss";
import clsx from "clsx";

const ICON = { size: 14, strokeWidth: 1.75, "aria-hidden": true } as const;

/** Core names the official filter groups in English; this table gives each
 * name its catalog key and leaves any other name as Core wrote it. */
const GROUP_NAMES: Record<string, MessageKey> = {
  "Course level": "courses.finder.group.level",
  "Day / delivery": "courses.finder.group.delivery",
  "Starting period": "courses.finder.group.start",
  "Course category": "courses.finder.group.category",
  "Requirement category": "courses.finder.group.requirement",
  "Teaching language": "courses.finder.group.language",
  "Official recommendations": "courses.finder.group.recommended",
  "Other official filters": "courses.finder.group.other",
};
const groupName = (name: string) =>
  GROUP_NAMES[name] ? t(GROUP_NAMES[name]) : name;

const TAG: Partial<Record<Condition["type"], MessageKey>> = {
  time: "courses.time",
  code: "courses.code",
  dept: "settings.main.department",
  level: "courses.level",
  format: "courses.format",
  lang: "common.language",
  kind: "courses.type",
  credits: "courses.credits",
};

/** How a schedule that is not a weekly slot reads in the result row. */
const SCHEDULE_KIND: Record<string, MessageKey> = {
  intensive: "courses.finder.scheduleIntensive",
  seminar: "courses.finder.scheduleSeminar",
  internship: "courses.finder.scheduleInternship",
  tba: "courses.finder.scheduleTba",
  "on-demand": "courses.finder.scheduleOnDemand",
};

// `DAYS` is the syllabus's own day notation (月火水…), a data format the
// finder query also parses, so weekly slots keep it in every language.
function schedule(course: FinderCourse) {
  return (
    course.schedule
      .map((s) =>
        s.kind === "weekly" && s.day && s.periods
          ? `${DAYS[s.day - 1] ?? s.day}${s.periods[0]}-${s.periods[1]}`
          : SCHEDULE_KIND[s.kind]
            ? t(SCHEDULE_KIND[s.kind])
            : s.kind,
      )
      .join(" ") || "—"
  );
}

function Highlight({ text, query }: { text: string; query: string }) {
  const index = query ? text.toLowerCase().indexOf(query.toLowerCase()) : -1;
  if (index < 0) return <>{text}</>;
  return (
    <>
      {text.slice(0, index)}
      <mark>{text.slice(index, index + query.length)}</mark>
      {text.slice(index + query.length)}
    </>
  );
}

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
 * Browser-address-bar style course search: type, pick a suggestion, conditions become
 * pills. Same kind = or, different kinds = and, "!" excludes. Clicking a timetable slot
 * toggles a time condition through the shared `finder`.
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
  const [open, setOpen] = useState(false);
  const [active, setActive] = useState(0);
  const {
    error,
    setError,
    selected,
    addPasted,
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
  } = useFinderSelection(finder, add, undo);
  const resultsRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const composing = useRef(false);
  const input = finder.input;

  // Search is local only. Core's planner downloads the year's catalog from
  // Isct-Data (the finder's reference run of that year); the finder re-reads
  // it when it lands. It needs no school account.
  const sync = useSync();
  const catalogRuns = runsFor(sync, ["reference"], String(year));
  const held = catalogRuns.flatMap((run) => (run.held ? [run.held] : []))[0];
  const downloading = catalogRuns.some((run) => !run.failure && !run.held);
  useEffect(() => {
    const focus = (event: KeyboardEvent) => {
      if (
        (event.metaKey || event.ctrlKey) &&
        event.key.toLowerCase() === "k" &&
        inputRef.current?.offsetParent
      ) {
        event.preventDefault();
        inputRef.current.focus();
        inputRef.current.select();
      }
    };
    addEventListener("keydown", focus);
    return () => removeEventListener("keydown", focus);
  }, []);

  // A closed search keeps its conditions and shows none of them.
  const view = enabled ? finder.page : undefined;
  const stored = view?.stored ?? 0;
  // Only an empty year waits on the download; a stored catalog stays usable
  // while Core renews it.
  const firstDownload = downloading && stored === 0;
  // Removed pills leave at once; committed ones show until Core answers.
  const factors = (view?.factors ?? [])
    .map((f) => ({
      ...f,
      alts: f.alts.filter((c) => finder.keys.includes(c.key)),
    }))
    .filter((f) => f.alts.length);
  const pendingPills = finder.pending.filter(
    (key) => enabled && !factors.some((f) => f.alts.some((c) => c.key === key)),
  );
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
  }, [rows.length, total, enabled]); // eslint-disable-line react-hooks/exhaustive-deps
  const conditionsKey = JSON.stringify([
    year,
    term,
    finder.keys,
    showUnavailable,
  ]);
  useEffect(() => {
    resultsRef.current?.scrollTo?.({ top: 0 });
  }, [conditionsKey]);
  const availableSuggestions = view?.suggestions ?? [];
  const suggestions: Suggestion[] = open ? availableSuggestions : [];
  // Which entry is chosen stays ours: Enter and Tab mean more here than
  // Mantine's keyboard handling knows, and an IME's must not count.
  const combobox = useCombobox({ opened: open && suggestions.length > 0 });
  const commit = (key: string) => {
    finder.commit(key);
    setActive(0);
    setOpen(false);
  };
  const apply = (s: Suggestion | undefined) => {
    if (!s) return;
    if (s.kind === "category") {
      finder.type(s.key);
      setActive(0);
      setOpen(true);
      inputRef.current?.focus();
    } else if (s.kind === "course")
      toggle(s.row); // keep the text: several matches can be picked in a row
    else commit(s.key);
  };

  const onKeyDown = (event: React.KeyboardEvent<HTMLInputElement>) => {
    // Enter or Tab that confirms a composition is the IME's, not a commit.
    if (event.nativeEvent.isComposing || event.keyCode === 229) return;
    if ((event.metaKey || event.ctrlKey) && event.key === "Enter") {
      event.preventDefault();
      addSelected();
    } else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      if (!availableSuggestions.length) return;
      setOpen(true);
      setActive((i) =>
        !open
          ? event.key === "ArrowDown"
            ? 0
            : availableSuggestions.length - 1
          : (i +
              (event.key === "ArrowDown" ? 1 : -1) +
              availableSuggestions.length) %
            availableSuggestions.length,
      );
    } else if (event.key === "Enter") {
      event.preventDefault();
      if (!input.trim() && chosen.length) addSelected();
      else if (suggestions[active]) apply(suggestions[active]);
      else if (input.trim()) commit(input.trim());
    } else if (event.key === "Tab" && input.trim() && suggestions.length) {
      event.preventDefault();
      apply(suggestions[active] ?? suggestions[0]);
    } else if (event.key === "Escape") {
      setOpen(false);
    } else if (event.key === "Backspace" && !input && finder.keys.length) {
      finder.replace((current) => current.slice(0, -1));
    }
  };
  // While an IME composes, the text is shown but not searched; the
  // composition's end searches the field as it then reads, whichever order
  // the webview sends its input and composition events in.
  const onChange = (value: string, composingNow = false) => {
    activate();
    finder.type(value, !composing.current && !composingNow);
    setActive(0);
    setOpen(true);
  };
  const onPaste = (event: React.ClipboardEvent<HTMLInputElement>) => {
    const text = event.clipboardData.getData("text");
    event.preventDefault();
    const field = event.currentTarget;
    const pasted =
      input.slice(0, field.selectionStart ?? input.length) +
      text +
      input.slice(field.selectionEnd ?? input.length);
    activate();
    void finder
      .paste(text)
      .then((next) => {
        if (!next) return;
        if (!next.pasteHandled) {
          onChange(pasted);
          return;
        }
        addPasted(next.pasted);
        setError(
          [
            next.ineligibleCodes.length
              ? `${t("courses.notEligible")}: ${next.ineligibleCodes.join(", ")}`
              : "",
            next.otherQuarterCodes.length
              ? `${t("courses.finder.notTaughtInQuarter", { quarter })}: ${next.otherQuarterCodes.join(", ")}`
              : "",
            next.missingCodes.length
              ? `${t("courses.notFound")}: ${next.missingCodes.join(", ")}`
              : "",
          ]
            .filter(Boolean)
            .join(" · "),
        );
      })
      .catch((reason) => setError(errorText(reason)));
  };

  const pillLabel = (c: Condition) =>
    c.type === "code" ||
    c.type === "time" ||
    c.type === "level" ||
    c.type === "dept"
      ? c.label
      : groupName(c.label);
  const filteredByText = live
    ? `· ${t("courses.finder.contains")} “${live}”`
    : "";

  return (
    <aside className={clsx(styles.listCard, styles.courseFinder)}>
      <header>
        <Stack gap="space1" className={styles.finderTitle}>
          <b>{enabled ? t("courses.findCourses") : term.replace("-", " ")}</b>
          <span>
            {!enabled
              ? roster.summary
              : firstDownload
                ? t("courses.downloadingTheYearCourseCatalog", { year })
                : view
                  ? t("courses.finder.catalogCount", { count: stored })
                  : t("common.loading")}
          </span>
        </Stack>
        {enabled ? (
          <CloseButton aria-label={t("common.close")} onClick={close} />
        ) : (
          <Group
            gap="space2"
            align="stretch"
            wrap="nowrap"
            className={styles.courseListTools}
          >
            {roster.tools}
          </Group>
        )}
      </header>

      <div className={styles.finderOmni}>
        <Combobox
          store={combobox}
          onOptionSubmit={(index) => apply(suggestions[Number(index)])}
        >
          <Combobox.DropdownTarget>
            <PillsInput id="course-finder-input">
              <Pill.Group>
                {factors.map((f) =>
                  f.alts.map((c, i) => (
                    <span key={c.key} className={styles.finderPillGroup}>
                      {i > 0 && <span className={styles.finderOr}>/</span>}
                      <RemovablePill
                        className={clsx(
                          styles.finderPill,
                          c.exclude ? styles.exclude : styles[c.type],
                        )}
                        removeLabel={`${t("common.remove")} ${pillLabel(c)}`}
                        onRemove={() =>
                          finder.replace((current) =>
                            current.filter((key) => key !== c.key),
                          )
                        }
                      >
                        {c.exclude ? (
                          <b>{t("courses.not")} </b>
                        ) : TAG[c.type] ? (
                          <b>{t(TAG[c.type]!)} </b>
                        ) : null}
                        {pillLabel(c)}
                        {LOCAL_TYPES.has(c.type) && !c.exclude && (
                          <i className={styles.finderLocal}>
                            {t("courses.finder.local")}
                          </i>
                        )}
                      </RemovablePill>
                    </span>
                  )),
                )}
                {pendingPills.map((key) => (
                  <Pill
                    key={key}
                    className={clsx(styles.finderPill, styles.pending)}
                    aria-busy
                  >
                    {key}
                  </Pill>
                ))}
                <PillsInput.Field
                  ref={inputRef}
                  value={input}
                  role="combobox"
                  aria-expanded={open && suggestions.length > 0}
                  aria-controls="course-finder-suggestions"
                  aria-activedescendant={
                    open && suggestions.length
                      ? `course-finder-s${active}`
                      : undefined
                  }
                  aria-label={t("courses.findCourses")}
                  title={t("courses.finder.pasteCodesHint")}
                  autoComplete="off"
                  spellCheck={false}
                  // The pills on screen, not the keys: before the first search
                  // the default keys have no pills yet and the box would be blank.
                  placeholder={
                    factors.length || pendingPills.length
                      ? ""
                      : t("courses.finder.searchBy")
                  }
                  onChange={(event) =>
                    onChange(
                      event.target.value,
                      (event.nativeEvent as InputEvent).isComposing,
                    )
                  }
                  onCompositionStart={() => {
                    composing.current = true;
                  }}
                  onCompositionEnd={(event) => {
                    composing.current = false;
                    onChange(event.currentTarget.value);
                  }}
                  onKeyDown={onKeyDown}
                  onPaste={onPaste}
                  onFocus={() => {
                    activate();
                    setOpen(true);
                  }}
                  onBlur={() => setTimeout(() => setOpen(false), 120)}
                />
              </Pill.Group>
            </PillsInput>
          </Combobox.DropdownTarget>
          <Combobox.Dropdown>
            <Combobox.Options
              id="course-finder-suggestions"
              className={styles.finderSuggestions}
            >
              {suggestions.map((s, i) => {
                const query = input.replace(/^!/, "").trim();
                return (
                  <Fragment
                    key={`${s.kind}-${s.kind === "course" ? s.row.course.id : s.key}`}
                  >
                    {suggestions[i - 1]?.kind !== s.kind && (
                      <div className={styles.finderHead}>
                        {
                          {
                            category: t("courses.filterCategories"),
                            condition: input.trim()
                              ? t("courses.conditions")
                              : t("courses.common"),
                            course: t("common.courses"),
                            text: t("courses.search"),
                          }[s.kind]
                        }
                      </div>
                    )}
                    <Combobox.Option
                      id={`course-finder-s${i}`}
                      value={String(i)}
                      active={i === active}
                      selected={i === active}
                      className={clsx(
                        s.kind === "course" && s.outside
                          ? [styles.finderSuggestion, styles.outside]
                          : styles.finderSuggestion,
                      )}
                      onMouseEnter={() => setActive(i)}
                    >
                      {s.kind === "category" && (
                        <>
                          <span>{groupName(s.label)}</span>
                          <ChevronRight
                            size={12}
                            strokeWidth={1.75}
                            aria-hidden
                          />
                        </>
                      )}
                      {s.kind === "condition" && (
                        <>
                          <span>
                            {s.condition.exclude ? (
                              <b>{t("courses.not")}</b>
                            ) : TAG[s.condition.type] ? (
                              <b>{t(TAG[s.condition.type]!)}</b>
                            ) : null}
                            <Highlight
                              text={pillLabel(s.condition)}
                              query={query}
                            />
                          </span>
                          {s.count >= 0 && (
                            <small className={clsx(!s.count && styles.zero)}>
                              {s.count}
                            </small>
                          )}
                        </>
                      )}
                      {s.kind === "course" && (
                        <>
                          <span>
                            {selected.has(s.row.course.id) && (
                              <Check
                                className={styles.finderCheck}
                                size={12}
                                strokeWidth={1.75}
                                aria-hidden
                              />
                            )}
                            <Highlight
                              text={s.row.course.title}
                              query={query}
                            />
                            <em>
                              <Highlight
                                text={s.row.course.code}
                                query={query}
                              />{" "}
                              · {schedule(s.row.course)} ·{" "}
                              {s.row.course.quarters.join(" ")}
                            </em>
                          </span>
                          <small>
                            {placed(s.row)
                              ? t("courses.onTimetable")
                              : selected.has(s.row.course.id)
                                ? t("courses.selected")
                                : s.outside
                                  ? t("courses.finder.outsideFilters")
                                  : t("courses.enterToSelect")}
                          </small>
                        </>
                      )}
                      {s.kind === "text" && (
                        <>
                          <span>
                            {s.key.startsWith("!")
                              ? `${t("courses.not")} “${query}”`
                              : `${t("courses.searchFor")} “${query}”`}
                          </span>
                          {s.count >= 0 && (
                            <small className={clsx(!s.count && styles.zero)}>
                              {s.count}
                            </small>
                          )}
                        </>
                      )}
                    </Combobox.Option>
                  </Fragment>
                );
              })}
            </Combobox.Options>
            <Combobox.Footer>
              <div className={styles.finderKeys}>
                <span>
                  <kbd>↑↓</kbd> {t("courses.finder.hintChoose")}
                </span>
                <span>
                  <kbd>↵</kbd> {t("courses.finder.hintApply")}
                </span>
                <span>
                  <kbd>Tab</kbd> {t("courses.finder.hintComplete")}
                </span>
                <span>
                  <kbd>!</kbd> {t("courses.finder.hintExclude")}
                </span>
              </div>
            </Combobox.Footer>
          </Combobox.Dropdown>
        </Combobox>
      </div>

      {!enabled ? (
        roster.body
      ) : (
        <>
          <div className={styles.finderStatus}>
            {/* No count until Core has searched: "0 courses" would read as an
            empty catalog. */}
            {view && (
              <span>
                {t("courses.finder.countCourses", { count: total })}{" "}
                {filteredByText}
                {duplicates > 0 && ` · ${t("courses.finder.duplicatesMerged")}`}
              </span>
            )}
            {(error || finder.error) && (
              <span className={styles.finderError}>
                {error || finder.error}
              </span>
            )}
            {/* What to do about a course the list does not show. */}
            <div>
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
            </div>
          </div>

          <div
            className={styles.finderResults}
            ref={resultsRef}
            aria-busy={firstDownload}
            onClick={() => setOpen(false)}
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
            <div
              style={{
                height: virtualRows.getTotalSize(),
                position: "relative",
              }}
            >
              {virtualRows.getVirtualItems().map((virtualRow) => {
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
                    className={clsx(
                      styles.finderRow,
                      isPlaced && styles.placed,
                      activeId === course.id && styles.active,
                    )}
                  >
                    <Checkbox
                      id={`finder-${course.id}`}
                      aria-label={t("courses.select")}
                      checked={selected.has(course.id)}
                      disabled={isPlaced || blocked || readOnly}
                      title={blocked ? unavailableLabel(row) : undefined}
                      onChange={() => toggle(row)}
                    />
                    <UnstyledButton
                      className={styles.finderMain}
                      onClick={() => openCourse?.(row)}
                    >
                      <b>
                        <Highlight text={course.title} query={live} />
                      </b>
                      <small>
                        <code>{course.code}</code> · {schedule(course)} ·{" "}
                        {course.quarters.join(" ")}
                        {` · ${creditText(course.credits, t)}`}
                        {matched.length > 0 && (
                          <em> · {matched.join(" / ")}</em>
                        )}
                      </small>
                      <span className={styles.finderBadges}>
                        {rec && (
                          <i className={styles.rec}>
                            {rec.group}
                            {rec.mark === "required"
                              ? " ◎"
                              : rec.mark
                                ? " ○"
                                : ` ${t("syncStatus.source.kyomu")}`}
                          </i>
                        )}
                        {clashes.length > 0 && (
                          <i
                            className={
                              clashesWithCourse(clashes)
                                ? styles.clash
                                : styles.eventClash
                            }
                          >
                            {clashText(clashes)}
                          </i>
                        )}
                        {blocked && (
                          <i className={styles.clash}>
                            {unavailableLabel(row)}
                          </i>
                        )}
                        {eligibilityUnknown && (
                          <i className={styles.eligibilityUnknown}>
                            {eligibilityNote}
                          </i>
                        )}
                      </span>
                    </UnstyledButton>
                    {isPlaced ? (
                      <i
                        className={clsx(
                          styles.finderPlaced,
                          isSaving && styles.saving,
                        )}
                        aria-busy={isSaving}
                      >
                        {isSaving
                          ? t("courses.addedSaving")
                          : t("courses.added")}
                      </i>
                    ) : (
                      <Button
                        className={styles.finderAdd}
                        size="compact-sm"
                        variant="outline"
                        disabled={readOnly || mutating || blocked}
                        title={blocked ? unavailableLabel(row) : undefined}
                        onClick={() => void addCourses([course])}
                      >
                        {t("common.add")}
                      </Button>
                    )}
                  </div>
                );
              })}
            </div>
            <Group
              ref={sentinel}
              gap={0}
              align="stretch"
              justify="center"
              wrap="nowrap"
              className={styles.finderLoadMore}
            >
              {rows.length < total && (
                <Button variant="subtle" onClick={() => finder.loadMore()}>
                  {t("courses.loadMoreCourses")}
                </Button>
              )}
            </Group>
          </div>

          <footer className={styles.finderFoot}>
            {lastAdded ? (
              <span>
                {t("courses.addedCount", { count: lastAdded.length })} ·{" "}
                <Button
                  variant="subtle"
                  disabled={mutating}
                  onClick={() => void undoLast()}
                >
                  {t("common.undo")}
                </Button>
              </span>
            ) : (
              <span>
                {chosen.length
                  ? `${chosen.length} ${t("courses.finder.countSelected")} · ${chosenCredits} ${t("common.creditsUnit")}${chosenClashes ? ` · ${chosenClashes} ${t("courses.finder.conflicts")}` : ""}`
                  : t("courses.nothingSelected")}
              </span>
            )}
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
          </footer>
        </>
      )}
    </aside>
  );
}
