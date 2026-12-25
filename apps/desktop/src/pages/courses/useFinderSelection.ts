import { errorText } from "../../lib/error-text";
import { useState } from "react";
import type { FinderCourse } from "../../lib/course-query";
import type { FinderRowView } from "../../platform/finder-query";
import type { Finder } from "./useFinder";

/** Core's standing says a row is never added: its subject passed, planned
 * already or awaiting its grade, or not one this study profile may take. */
export const unavailable = (row: FinderRowView) =>
  row.standing !== "open" &&
  row.standing !== "clash" &&
  row.standing !== "placed";

/** The row's subject is on the record or plan already. */
export const taken = (row: FinderRowView) =>
  row.standing === "passed" ||
  row.standing === "planned" ||
  row.standing === "awaiting";

/** The catalog the year on screen is planned from (Core's `catalogYears`),
 * once the quarter on screen's page is in. */
const catalogOf = (finder: Finder) =>
  finder.stale ? undefined : finder.page?.catalogYears.join();

/** A result as the finder has it now (credits, clashes and standing follow
 * the plan); one that has left the results reads as it was picked. */
const latest = (finder: Finder, row: FinderRowView) =>
  finder.rows.find((shown) => shown.course.id === row.course.id) ?? row;

/** Picked from another catalog than the one the year is planned from now,
 * and not among the results: the year's own timetable replaced it, so it is
 * picked again. A result that only left the results for another search is
 * still one of the year's classes. */
const replacedSince = (
  finder: Finder,
  row: FinderRowView,
  then: string | undefined,
) => {
  const now = catalogOf(finder);
  return (
    now !== undefined &&
    then !== now &&
    !finder.rows.some((shown) => shown.course.id === row.course.id)
  );
};

/** An add the row shows before Core confirms it. `after` is the last
 * request sent when it settled; a page sent later is authoritative. */
type Mark = { placed: boolean; saving: boolean; after: number };

/** A ticked row as it was ticked, and the catalog its year was planned from
 * then (Core's `catalogYears`). */
type Pick = { row: FinderRowView; catalog?: string };

const NONE: ReadonlyMap<string, Pick> = new Map();

/** Classes of one subject (Core's `oneClassOf`): one replaces the other. */
const oneCourse = (a: FinderRowView, b: FinderRowView) =>
  a.oneClassOf.some((subject) => b.oneClassOf.includes(subject));

export type FinderSelection = ReturnType<typeof useFinderSelection>;

/** The rows ticked in the year on screen: another year keeps its own, so an
 * add never takes a course ticked in another year. */
export function useFinderSelection(
  finder: Finder,
  year: number,
  add: (rows: FinderRowView[]) => Promise<unknown>,
) {
  const [error, setError] = useState("");
  const [picks, setPicks] = useState<
    ReadonlyMap<number, ReadonlyMap<string, Pick>>
  >(() => new Map());
  const selected = picks.get(year) ?? NONE;
  // The rows shown are another quarter's until this one's come: none of
  // them is ticked or added meanwhile.
  const waiting = finder.stale;
  const pick = (update: (ticks: Map<string, Pick>) => void) =>
    setPicks((all) => {
      const next = new Map(all.get(year));
      update(next);
      return new Map(all).set(year, next);
    });
  const catalog = catalogOf(finder);
  const outdated = [...selected.values()].flatMap(({ row, catalog: then }) =>
    replacedSince(finder, row, then) ? [row] : [],
  );
  // Of a subject one class is ticked: another replaces it.
  const keep = (ticks: Map<string, Pick>, row: FinderRowView) => {
    for (const [id, other] of ticks)
      if (oneCourse(other.row, row)) ticks.delete(id);
    ticks.set(row.course.id, { row, catalog });
  };
  const [marks, setMarks] = useState<Map<string, Mark>>(() => new Map());
  const [mutating, setMutating] = useState(false);
  const placed = (row: FinderRowView) => {
    const mark = marks.get(row.course.id);
    return mark && finder.shown <= mark.after ? mark.placed : row.placed;
  };
  const saving = (row: FinderRowView) =>
    Boolean(marks.get(row.course.id)?.saving);

  const chosen = [...selected.values()]
    .flatMap(({ row }) => (outdated.includes(row) ? [] : [latest(finder, row)]))
    .filter((row) => !unavailable(row) && !placed(row));
  const chosenCredits = chosen.reduce((sum, row) => sum + row.credits, 0);
  const chosenClashes = chosen.filter((row) => row.standing === "clash").length;
  const toggle = (row: FinderRowView) => {
    if (waiting || placed(row) || unavailable(row)) return;
    pick((ticks) => {
      if (!ticks.delete(row.course.id)) keep(ticks, row);
    });
  };
  const mark = (courses: FinderCourse[], next: Mark | undefined) =>
    setMarks((current) => {
      const marked = new Map(current);
      for (const course of courses)
        if (next) marked.set(course.id, next);
        else marked.delete(course.id);
      return marked;
    });
  // The rows say "Added" at once; a failed write puts them back. Added,
  // they and other classes of their subjects leave the ticks.
  const addCourses = async (rows: FinderRowView[]) => {
    if (mutating || waiting) return;
    const courses = rows.map((row) => row.course);
    setMutating(true);
    setError("");
    mark(courses, { placed: true, saving: true, after: Infinity });
    try {
      await add(rows);
      mark(courses, { placed: true, saving: false, after: finder.issued() });
      pick((ticks) => {
        for (const [id, { row: ticked }] of ticks)
          if (
            rows.some((row) => row.course.id === id || oneCourse(row, ticked))
          )
            ticks.delete(id);
      });
    } catch (reason) {
      mark(courses, undefined);
      setError(errorText(reason));
    } finally {
      setMutating(false);
    }
  };
  const addSelected = () => {
    if (!chosen.length) return;
    void addCourses(chosen);
  };

  const addPasted = (rows: FinderRowView[]) =>
    pick((ticks) => rows.forEach((row) => keep(ticks, row)));

  const clearSelected = () => pick((ticks) => ticks.clear());

  return {
    error,
    setError,
    selected,
    outdated,
    waiting,
    addPasted,
    clearSelected,
    mutating,
    placed,
    saving,
    toggle,
    chosen,
    chosenCredits,
    chosenClashes,
    addCourses,
    addSelected,
  };
}
