import { useState } from "react";
import type {
  FinderRowView,
  RequiredCourse,
  RequiredCourses,
} from "../../generated/persistence";

export type RequiredChoice = { on?: boolean; classId?: string };

/** A group's trial to change: another of the group's courses takes its
 * place ("Replace"), and none is added beside it. */
export const replacingTrial = (group?: RequiredCourse[]) =>
  group?.find((other) => other.status === "needsChange" && other.trial);

/** Tracks ticked courses and picked classes inside `RequiredCoursesDialog`. */
export function useRequiredChoices(view?: RequiredCourses) {
  const [choices, setChoices] = useState<Record<string, RequiredChoice>>({});

  const choose = (
    code: string,
    choice: RequiredChoice,
    group?: RequiredCourse[],
  ) =>
    setChoices((current) => ({
      ...current,
      // A group counts one course: ticking one clears the others.
      ...(choice.on && group
        ? Object.fromEntries(
            group.map((other) => [
              other.code,
              { ...current[other.code], on: false },
            ]),
          )
        : {}),
      [code]: { ...current[code], ...choice },
    }));

  const chosenClass = (course: RequiredCourse) => {
    const id = choices[course.code]?.classId ?? course.picked;
    return id ? course.classes.find((row) => row.course.id === id) : undefined;
  };

  const included = (course: RequiredCourse, group?: RequiredCourse[]) =>
    course.status === "open" &&
    !replacingTrial(group) &&
    (choices[course.code]?.on ?? course.suggested);

  // "Select all" ticks or clears what Core suggests, keeping the classes
  // the person chose.
  const suggested = (view?.courses ?? []).filter(
    (course) => course.status === "open" && course.suggested,
  );
  const ticked = suggested.filter((course) => included(course)).length;

  const selectAll = (on: boolean) =>
    setChoices((current) =>
      Object.fromEntries([
        ...Object.entries(current),
        ...suggested.map((course) => [
          course.code,
          { ...current[course.code], on },
        ]),
      ]),
    );

  // Core lists a subject once: an elective is never also required.
  const rows: FinderRowView[] = [
    ...[...(view?.courses ?? []), ...(view?.electives ?? [])].filter((course) =>
      included(course),
    ),
    ...(view?.groups ?? []).flatMap((group) =>
      group.courses.filter((course) => included(course, group.courses)),
    ),
  ].flatMap((course) => chosenClass(course) ?? []);

  return {
    choose,
    chosenClass,
    included,
    suggested,
    ticked,
    selectAll,
    rows,
  };
}
