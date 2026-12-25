import { Check, ChevronRight } from "lucide-react";
import { Checkbox, cx, UiButton } from "../../components/ui";
import {
  clashText,
  scheduleText,
  type Condition,
  type Suggestion,
} from "../../lib/course-query";
import { creditText, withTerms } from "../../lib/academic";
import type { FinderRowView } from "../../platform/finder-query";
import type {
  CourseEligibility,
  RowStanding,
} from "../../generated/persistence";
import { t, type MessageKey } from "../../i18n";
import { taken, unavailable } from "./useFinderSelection";

/** Core names the official filter groups and its own conditions in English;
 * this table gives each name its catalog key and leaves any other name as
 * Core wrote it. */
const GROUP_NAMES: Record<string, MessageKey> = {
  Recommended: "courses.finder.condition.recommended",
  Required: "courses.finder.condition.required",
  "No conflict": "courses.finder.condition.free",
  "English-taught": "courses.finder.condition.english",
  "Japanese-taught": "courses.finder.condition.japanese",
  Intensive: "courses.finder.condition.intensive",
  Seminar: "courses.finder.condition.seminar",
  "Course level": "courses.finder.group.level",
  Quarter: "common.quarter",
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
  quarter: "common.quarter",
  time: "courses.time",
  code: "courses.code",
  dept: "settings.main.department",
  level: "courses.level",
  format: "courses.format",
  lang: "common.language",
  kind: "courses.type",
  credits: "courses.credits",
};

/** The quarters of `year` the school has not published yet, one line per
 * earlier year whose syllabus stands in for them (Core's `catalogYears`). */
export function BorrowedCatalog({
  year,
  catalogYears = [],
}: {
  year: number;
  catalogYears?: readonly number[];
}) {
  return [...new Set(catalogYears)]
    .filter((catalogYear) => catalogYear !== year)
    .map((catalogYear) => (
      <span key={catalogYear}>
        {t("courses.finder.borrowedCatalog", {
          year,
          catalogYear,
          quarters: catalogYears
            .flatMap((source, index) =>
              source === catalogYear ? [`${index + 1}Q`] : [],
            )
            .join(" "),
        })}
      </span>
    ));
}

/** What a condition is, in bold before its value: "not" for an exclusion,
 * else its kind ("Quarter", "Time") when it has one. A pill and a suggestion
 * name it alike. */
export function ConditionTag({ condition }: { condition: Condition }) {
  const tag = condition.exclude ? "courses.not" : TAG[condition.type];
  return tag ? <b>{t(tag)}</b> : null;
}

/** How many courses a suggestion would leave; none when it is not counted. */
function Count({ count }: { count: number }) {
  return count >= 0 ? (
    <small className={count ? "" : "zero"}>{count}</small>
  ) : null;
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
  row.standing === "passed"
    ? t("courses.finder.passedHint")
    : row.standing === "planned" || row.standing === "awaiting"
      ? withTerms(t(STANDING[row.standing]), row.terms)
      : (eligibilityLabel(row.eligibility) ??
        t("courses.notAvailableForThisStudy"));
/** Why the class open in the syllabus panel adds nothing, as the list says
 * it, from Core's row for it now (`now`): none when the year's timetable no
 * longer has it, which is picked again, or a course the search does not
 * offer to add. None while it can be added. */
export const addBlock = (now: FinderRowView | null, opened: FinderRowView) =>
  !now
    ? t("courses.finder.pickAgain", { codes: opened.course.code })
    : unavailable(now)
      ? unavailableLabel(now)
      : undefined;
export const STANDING: Record<RowStanding, MessageKey> = {
  open: "courses.finder.standing.open",
  clash: "courses.finder.standing.clash",
  placed: "courses.finder.standing.placed",
  planned: "courses.added",
  awaiting: "courses.awaitingGrade",
  passed: "courses.finder.standing.passed",
  ineligible: "courses.finder.standing.ineligible",
};

/** A pill's or condition's name as the person reads it. */
export const pillLabel = (c: Condition) =>
  c.type === "credits"
    ? t("courses.creditTotal", { count: Number(c.values[0]) })
    : c.type === "code" ||
        c.type === "time" ||
        c.type === "level" ||
        c.type === "dept" ||
        c.type === "quarter"
      ? c.label
      : groupName(c.label);

/** What the typed word offers, grouped by kind, with the keys that work. */
export function FinderSuggestions({
  suggestions,
  active,
  input,
  selected,
  placed,
  apply,
}: {
  suggestions: Suggestion[];
  /** The one the arrow keys picked; -1 for none. */
  active: number;
  input: string;
  selected: ReadonlyMap<string, unknown>;
  placed: (row: FinderRowView) => boolean;
  apply: (suggestion: Suggestion) => void;
}) {
  return (
    <div
      className="finderSuggestions"
      id="course-finder-suggestions"
      role="listbox"
      onMouseDown={(event) => event.preventDefault()}
    >
      {suggestions.map((s, i) => {
        const head = {
          category: t("courses.filterCategories"),
          condition: input.trim()
            ? t("courses.conditions")
            : t("courses.common"),
          course: t("common.courses"),
          text: t("courses.search"),
        }[s.kind];
        const prev = suggestions[i - 1];
        const showHead = !prev || prev.kind !== s.kind;
        const query = input.replace(/^!/, "").trim();
        return (
          <div
            key={`${s.kind}-${s.kind === "course" ? s.row.course.id : s.key}`}
          >
            {showHead && <div className="finderHead">{head}</div>}
            <div
              id={`course-finder-s${i}`}
              role="option"
              aria-selected={i === active}
              className={
                s.kind === "course" && s.outside
                  ? "finderSuggestion outside"
                  : "finderSuggestion"
              }
              // Pointing only highlights; Enter keeps to the keys'
              // pick, so a resting pointer never changes what it does.
              onClick={() => apply(s)}
            >
              {s.kind === "category" && (
                <>
                  <span>{groupName(s.label)}</span>
                  <ChevronRight size={12} strokeWidth={1.75} aria-hidden />
                </>
              )}
              {s.kind === "condition" && (
                <>
                  <span>
                    <ConditionTag condition={s.condition} />
                    <Highlight text={pillLabel(s.condition)} query={query} />
                  </span>
                  <Count count={s.count} />
                </>
              )}
              {s.kind === "course" && (
                <>
                  <span>
                    {selected.has(s.row.course.id) && (
                      <Check
                        className="finderCheck"
                        size={12}
                        strokeWidth={1.75}
                        aria-hidden
                      />
                    )}
                    <Highlight text={s.row.course.title} query={query} />
                    <em>
                      <Highlight text={s.row.course.code} query={query} /> ·{" "}
                      {scheduleText(s.row.course)} ·{" "}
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
                  <Count count={s.count} />
                </>
              )}
            </div>
          </div>
        );
      })}
      <div className="finderKeys">
        <span>
          <kbd>↑↓</kbd> {t("courses.finder.hintChoose")}
        </span>
        <span>
          <kbd>↵</kbd>{" "}
          {input.trim()
            ? t("courses.finder.hintEnter")
            : t("courses.finder.hintEnterList")}
        </span>
        <span>
          <kbd>Tab</kbd> {t("courses.finder.hintComplete")}
        </span>
        <span>
          <kbd>!</kbd> {t("courses.finder.hintExclude")}
        </span>
        <span>
          <kbd>←</kbd> {t("courses.finder.hintPills")}
        </span>
      </div>
    </div>
  );
}

/** The id of a result's cell: 0 its checkbox, 1 the course, 2 its Add. */
export const finderCellId = (courseId: string, column: number) =>
  `finder-${courseId}${["", "-open", "-add"][column]}`;

/** One search result: pick it, open its syllabus, or add it. */
export function FinderResultRow({
  row,
  year,
  live,
  active,
  selected,
  placed,
  saving,
  disabled,
  busy,
  toggle,
  open,
  add,
  cursor,
}: {
  row: FinderRowView;
  /** The year on screen; a row from another year's syllabus says so. */
  year: number;
  /** The typed text to highlight. */
  live: string;
  /** Its syllabus is open. */
  active: boolean;
  selected: boolean;
  placed: boolean;
  saving: boolean;
  /** Nothing can be added: read-only, or the row is another quarter's,
   * shown until this one's come. */
  disabled: boolean;
  /** An add or undo is being saved. */
  busy: boolean;
  toggle: () => void;
  open: () => void;
  add: () => void;
  /** The cell the arrow keys are on (`finderCellId`'s column), if any. The
   * cells leave the Tab order: the search box moves through the rows. */
  cursor?: number;
}) {
  const { course, matched } = row;
  const blocked = unavailable(row);
  const eligibilityNote = eligibilityLabel(row.eligibility);
  const eligibilityUnknown =
    row.eligibility?.status === "unknown" && Boolean(eligibilityNote);
  const rec = row.recommended;
  const clashes = placed ? [] : row.clashes;
  return (
    <div
      className={cx(
        "finderRow",
        placed && "placed",
        taken(row) && "taken",
        active && "active",
        cursor !== undefined && "cursor",
      )}
    >
      <Checkbox
        id={finderCellId(course.id, 0)}
        tabIndex={-1}
        data-cursor={cursor === 0 || undefined}
        aria-label={t("courses.select")}
        checked={selected}
        disabled={placed || blocked || disabled}
        title={blocked ? unavailableLabel(row) : undefined}
        onCheckedChange={toggle}
      />
      <button
        type="button"
        id={finderCellId(course.id, 1)}
        tabIndex={-1}
        data-cursor={cursor === 1 || undefined}
        className="finderMain"
        onClick={open}
      >
        <b>
          <Highlight text={course.title} query={live} />
        </b>
        <small>
          <code>{course.code}</code> · {scheduleText(course)} ·{" "}
          {course.quarters.join(" ")}
          {course.year !== year &&
            ` · ${t("courses.syllabusOfYear", { year: course.year })}`}
          {` · ${creditText(course.credits, t)}`}
          {matched.length > 0 && <em> · {matched.join(" / ")}</em>}
        </small>
        <span className="finderBadges">
          {rec && (
            <i className="rec">
              {rec.group}
              {rec.mark === "required"
                ? " ◎"
                : rec.mark
                  ? " ○"
                  : ` ${t("syncStatus.source.kyomu")}`}
            </i>
          )}
          {clashes.length > 0 && (
            <i className={row.standing === "clash" ? "clash" : "eventClash"}>
              {clashText(clashes)}
            </i>
          )}
          {blocked && <i className="clash">{unavailableLabel(row)}</i>}
          {eligibilityUnknown && (
            <i className="eligibilityUnknown">{eligibilityNote}</i>
          )}
        </span>
      </button>
      {placed ? (
        <i
          id={finderCellId(course.id, 2)}
          data-cursor={cursor === 2 || undefined}
          className={cx("finderPlaced", saving && "saving")}
          aria-busy={saving}
        >
          {saving ? t("courses.addedSaving") : t("courses.added")}
        </i>
      ) : (
        <UiButton
          type="button"
          id={finderCellId(course.id, 2)}
          tabIndex={-1}
          data-cursor={cursor === 2 || undefined}
          className="finderAdd"
          disabled={disabled || busy || blocked}
          title={blocked ? unavailableLabel(row) : undefined}
          onClick={add}
        >
          {t("common.add")}
        </UiButton>
      )}
    </div>
  );
}
