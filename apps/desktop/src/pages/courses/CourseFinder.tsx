import { errorText } from "../../lib/error-text";
import { X } from "lucide-react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { Paper } from "../../components/ui";
import { useEffect, useRef, useState } from "react";
import { LOCAL_TYPES, type Suggestion } from "../../lib/course-query";
import type { TermId } from "../../lib/model";
import type { FinderRowView } from "../../platform/finder-query";
import { runsFor } from "../../platform/sync";
import { useSync } from "../../store/sync";
import { t } from "../../i18n";
import type { Finder } from "./useFinder";
import { SIDE_HOME, usePlannerSides } from "./sides";
import { useResultCursor } from "./useResultCursor";
import { useFinderSelection } from "./useFinderSelection";
import {
  finderCellId,
  FinderSuggestions,
  ConditionTag,
  pillLabel,
  BorrowedCatalog,
} from "./FinderParts";
import { FinderFooter, FinderHeader, FinderResultList } from "./FinderSections";
import { termQuarter } from "../../lib/academic";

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
  finder,
  years = [],
  add,
  manual,
  summary,
  openCourse,
  activeId,
  readOnly = false,
}: {
  year: number;
  term: TermId;
  enabled: boolean;
  activate: () => void;
  finder: Finder;
  /** The years of study an add can go to; the one on screen when empty. */
  years?: number[];
  /** Plans the rows in `termId`: the quarter on screen, or that quarter of
   * another year. */
  add: (rows: FinderRowView[], termId: TermId) => Promise<unknown>;
  manual?: () => void;
  /** Shows a result's syllabus details (over the timetable). */
  openCourse?: (row: FinderRowView) => void;
  /** The result whose details are open. */
  activeId?: string;
  readOnly?: boolean;
  /** What is on this quarter's timetable, e.g. "3 on timetable". */
  summary?: string;
}) {
  const [open, setOpen] = useState(false);
  // No suggestion is picked until the arrow keys pick one: Enter then
  // searches what was typed, whatever the list shows.
  const [active, setActive] = useState(-1);
  // The year an add goes to; the clashes shown are still the year on screen's.
  // Another year on screen starts from that year again.
  const [target, setTarget] = useState({ shown: year, year });
  const targetYear = target.shown === year ? target.year : year;
  const setTargetYear = (item: number) =>
    setTarget({ shown: year, year: item });
  const targetTerm = `${targetYear}-${termQuarter(term)}` as TermId;
  const selection = useFinderSelection(finder, year, (rows) =>
    add(rows, targetTerm),
  );
  const { error, setError, selected, addPasted, placed, toggle, addSelected } =
    selection;
  const resultsRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const composing = useRef(false);
  // Leaving the box closes the list a moment later, so a click can land
  // first; coming back to it, or a click on it, keeps the list open.
  const closing = useRef<ReturnType<typeof setTimeout>>(undefined);
  // A focus that is not a visit to the box opens no suggestions.
  const quiet = useRef(false);
  const sides = usePlannerSides();
  // The list opens and closes with no suggestion picked.
  const openList = () => {
    clearTimeout(closing.current);
    setActive(-1);
    setOpen(true);
  };
  const closeList = () => {
    setActive(-1);
    setOpen(false);
  };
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

  const view = finder.page;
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
    (key) => !factors.some((f) => f.alts.some((c) => c.key === key)),
  );
  // The pills in the order shown. Left and Right move through them from the
  // start of the text, and Backspace or Delete removes the one moved to; the
  // focus stays in the text box.
  const pillKeys = factors.flatMap((f) => f.alts.map((c) => c.key));
  const [pillFocus, setPillFocus] = useState<string | null>(null);
  const focusedPill =
    pillFocus !== null && pillKeys.includes(pillFocus) ? pillFocus : null;
  const removePill = (key: string) =>
    finder.replace((current) => current.filter((item) => item !== key));
  const duplicates = view?.duplicates ?? 0;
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
  const conditionsKey = JSON.stringify([
    year,
    term,
    finder.keys,
    finder.includeIneligible,
    view?.levels,
  ]);
  const cursor = useResultCursor({
    rows,
    virtualRows,
    search: conditionsKey,
    loadMore: finder.loadMore,
  });
  const at = cursor.at;
  const enterList = () => {
    setPillFocus(null);
    closeList();
    cursor.enter();
  };
  const availableSuggestions = view?.suggestions ?? [];
  const suggestions: Suggestion[] = open ? availableSuggestions : [];
  const commit = (key: string) => {
    finder.commit(key);
    closeList();
  };
  const apply = (s: Suggestion | undefined) => {
    if (!s) return;
    if (s.kind === "category") {
      finder.type(s.key);
      openList();
      inputRef.current?.focus();
    } else if (s.kind === "course")
      toggle(s.row); // keep the text: several matches can be picked in a row
    else commit(s.key);
  };
  // Tab completes the word to the condition it names, never to a course.
  const completion = suggestions.find(
    (s) => s.kind === "category" || s.kind === "condition",
  );

  /** Left, Right, Backspace and Delete on the pills; true when handled. */
  const onPillKey = (event: React.KeyboardEvent<HTMLInputElement>) => {
    const at = focusedPill === null ? -1 : pillKeys.indexOf(focusedPill);
    const field = event.currentTarget;
    const textStart = field.selectionStart === 0 && field.selectionEnd === 0;
    if (event.key === "ArrowLeft" && at === 0) {
      // Left from the first pill goes on to the timetable side.
      sides?.toTimetable();
    } else if (
      event.key === "ArrowLeft" &&
      (at > 0 || (at < 0 && textStart && pillKeys.length))
    ) {
      setPillFocus(pillKeys[at < 0 ? pillKeys.length - 1 : at - 1] ?? null);
    } else if (at < 0) {
      // With no pill moved to, the keys are the text's.
      return false;
    } else if (event.key === "ArrowRight") {
      setPillFocus(pillKeys[at + 1] ?? null);
    } else if (event.key === "Backspace" || event.key === "Delete") {
      removePill(pillKeys[at]!);
      // Backspace goes on leftwards, Delete to the pill that moves in.
      setPillFocus(
        pillKeys[event.key === "Backspace" ? at - 1 : at + 1] ?? null,
      );
    } else {
      // Any other key leaves the pills; Escape does no more than that.
      setPillFocus(null);
      return event.key === "Escape";
    }
    return true;
  };

  const onKeyDown = (event: React.KeyboardEvent<HTMLInputElement>) => {
    // Enter or Tab that confirms a composition is the IME's, not a commit.
    if (event.nativeEvent.isComposing || event.keyCode === 229) return;
    if (cursor.onKey(event) || onPillKey(event)) {
      event.preventDefault();
    } else if ((event.metaKey || event.ctrlKey) && event.key === "Enter") {
      event.preventDefault();
      addSelected();
    } else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      const count = availableSuggestions.length;
      if (!count) return;
      // A closed list only opens, as typing opens it: the keys stay in the
      // box until the next Down goes into the list.
      if (!open) {
        openList();
        return;
      }
      // Down stops at the last; Up from the first comes back to the box.
      setActive((i) =>
        event.key === "ArrowDown"
          ? Math.min(i + 1, count - 1)
          : Math.max(i - 1, -1),
      );
    } else if (event.key === "Enter") {
      event.preventDefault();
      if (suggestions[active]) apply(suggestions[active]);
      else if (input.trim()) commit(input.trim());
      else if (rows.length) enterList();
    } else if (event.key === "Tab" && input.trim() && open) {
      const pick = suggestions[active] ?? completion;
      if (!pick || pick.kind === "course") return;
      event.preventDefault();
      apply(pick);
    } else if (event.key === "Escape") {
      // Closing the list first, then the typed word.
      if (open && suggestions.length) closeList();
      else if (input) finder.type("");
      else return;
      event.preventDefault();
    } else if (event.key === "Backspace" && !input && pillKeys.length) {
      removePill(pillKeys[pillKeys.length - 1]!);
    } else if (event.key === "ArrowLeft" && !input && !pillKeys.length) {
      // An empty box is the search's left edge.
      if (sides?.toTimetable()) event.preventDefault();
    }
  };
  // While an IME composes, the text is shown but not searched; the
  // composition's end searches the field as it then reads, whichever order
  // the webview sends its input and composition events in.
  const onChange = (value: string, composingNow = false) => {
    activate();
    cursor.clear();
    finder.type(value, !composing.current && !composingNow);
    openList();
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

  const filteredByText = live
    ? `· ${t("courses.finder.contains")} “${live}”`
    : "";

  return (
    <Paper component="aside" className="listCard courseFinder">
      <FinderHeader
        year={year}
        term={term}
        summary={summary}
        enabled={enabled}
        finder={finder}
        factors={factors}
        firstDownload={firstDownload}
        manual={manual}
        onError={setError}
      />

      <div className="finderOmni">
        {/* Every click opens the list, the input already focused or not:
            after a pick it stays focused, so focus alone would not. */}
        <div
          className="finderBar"
          // The keys act on a pill or a course, not on the text.
          data-keys-away={focusedPill !== null || at !== null || undefined}
          onClick={() => {
            inputRef.current?.focus();
            setPillFocus(null);
            cursor.clear();
            openList();
          }}
        >
          {factors.map((f) =>
            f.alts.map((c, i) => (
              <span key={c.key} className="finderPillGroup">
                {i > 0 && <span className="finderOr">/</span>}
                <button
                  type="button"
                  id={`course-finder-p${pillKeys.indexOf(c.key)}`}
                  className={`finderPill ${c.exclude ? "exclude" : c.type}`}
                  data-focused={c.key === focusedPill || undefined}
                  title={t("common.remove")}
                  onClick={(event) => {
                    event.stopPropagation();
                    removePill(c.key);
                  }}
                >
                  <ConditionTag condition={c} />
                  {pillLabel(c)}
                  {LOCAL_TYPES.has(c.type) && !c.exclude && (
                    <i className="finderLocal">{t("courses.finder.local")}</i>
                  )}
                  <X size={12} strokeWidth={1.75} aria-hidden />
                </button>
              </span>
            )),
          )}
          {pendingPills.map((key) => (
            <span key={key} className="finderPillGroup">
              <span className="finderPill pending" aria-busy="true">
                {key}
              </span>
            </span>
          ))}
          <input
            ref={inputRef}
            id="course-finder-input"
            value={input}
            role="combobox"
            aria-expanded={open && suggestions.length > 0}
            aria-controls="course-finder-suggestions course-finder-results"
            aria-activedescendant={
              focusedPill !== null
                ? `course-finder-p${pillKeys.indexOf(focusedPill)}`
                : at
                  ? finderCellId(rows[at.index]!.course.id, at.column)
                  : open && suggestions[active]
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
                : t("courses.titleCode34Teacher")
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
            {...{ [SIDE_HOME]: "" }}
            onFocus={() => {
              activate();
              // Back from the timetable side, the keys are where they were.
              if (!cursor.resume() && !quiet.current) openList();
            }}
            onBlur={() => {
              setPillFocus(null);
              cursor.clear();
              closing.current = setTimeout(closeList, 120);
            }}
          />
        </div>
        {open && suggestions.length > 0 && (
          <FinderSuggestions
            suggestions={suggestions}
            active={active}
            input={input}
            selected={selected}
            placed={placed}
            apply={apply}
          />
        )}
      </div>

      <div className="finderStatus">
        {/* Quarters the school has not published yet, by the year that
            stands in for them. */}
        <BorrowedCatalog year={year} catalogYears={view?.catalogYears} />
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
          <span className="finderError">{error || finder.error}</span>
        )}
      </div>

      <FinderResultList
        year={year}
        enabled={enabled}
        finder={finder}
        selection={selection}
        virtualRows={virtualRows}
        resultsRef={resultsRef}
        cursor={cursor}
        firstDownload={firstDownload}
        held={held}
        activeId={activeId}
        readOnly={readOnly}
        openCourse={openCourse}
        onClick={closeList}
        onRowMouseDown={() => {
          // The mouse takes over from the arrow keys.
          cursor.clear();
          quiet.current = true;
          inputRef.current?.focus();
          quiet.current = false;
        }}
      />

      <FinderFooter
        year={year}
        term={term}
        years={years}
        targetYear={targetYear}
        setTargetYear={setTargetYear}
        selection={selection}
      />
    </Paper>
  );
}
