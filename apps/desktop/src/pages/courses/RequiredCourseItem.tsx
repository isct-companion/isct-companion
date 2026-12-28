import { Checkbox, Select, Tag, UiButton } from "../../components/ui";
import type {
  FinderRowView,
  RequiredCourse,
  RequiredStatus,
} from "../../generated/persistence";
import { t, type MessageKey } from "../../i18n";
import { withTerms } from "../../lib/academic";
import {
  classLabel,
  clashText,
  scheduleText,
  type FinderCourse,
} from "../../lib/course-query";
import { replacingTrial, type RequiredChoice } from "./useRequiredChoices";

const STATUS: Record<Exclude<RequiredStatus, "open">, MessageKey> = {
  passed: "courses.finder.standing.passed",
  planned: "courses.added",
  awaiting: "courses.awaitingGrade",
  held: "courses.required.held",
  ineligible: "courses.required.ineligible",
  notOffered: "courses.required.notOffered",
  needsChange: "courses.required.needsChange",
};

/** The course's state, with the quarters it is planned or was taken in,
 * or why the class shown is not picked for the person. */
const statusText = (course: RequiredCourse, row?: FinderRowView) => {
  if (course.status === "planned" || course.status === "awaiting")
    return withTerms(t(STATUS[course.status]), course.terms);
  if (course.status !== "open") return t(STATUS[course.status]);
  if (row && course.unready[row.course.id])
    return t(`courses.required.${course.unready[row.course.id]}`);
  return "";
};

/** The quarters of the class to add, or of every class while none is
 * picked. */
const courseQuarters = (course: RequiredCourse, row?: FinderRowView) => {
  if (row) return row.course.quarters;
  if (course.status !== "open") return [];
  return [
    ...new Set(course.classes.flatMap(({ course: entry }) => entry.quarters)),
  ].sort();
};

/** A trial draft to change takes one of the year's classes; the rest pick
 * among theirs when there is more than one. */
const choosesClass = (course: RequiredCourse) =>
  course.status === "needsChange"
    ? course.classes.length > 0
    : course.status === "open" && course.classes.length > 1;

/** A trial to change takes another class of its course, or in a group
 * another of its courses in its place, keeping its note. */
const swapTarget = (course: RequiredCourse, replaced?: RequiredCourse) => {
  if (course.status === "needsChange") return course;
  if (course.status === "open") return replaced;
  return undefined;
};

/** One course of any list: ticked to add, with the class to add. */
export function RequiredCourseItem({
  course,
  group,
  row,
  checked,
  saving,
  choose,
  changeClass,
}: {
  course: RequiredCourse;
  group?: RequiredCourse[];
  row?: FinderRowView;
  checked: boolean;
  saving: boolean;
  choose: (
    code: string,
    choice: RequiredChoice,
    group?: RequiredCourse[],
  ) => void;
  changeClass: (courseId: string, title: string, course: FinderCourse) => void;
}) {
  const title = row?.course.title ?? course.title;
  const replaced = replacingTrial(group);
  const swap = swapTarget(course, replaced);
  return (
    <li>
      <Checkbox
        checked={checked}
        disabled={course.status !== "open" || !row || !!replaced || saving}
        onCheckedChange={(on) =>
          choose(course.code, { on: on === true }, group)
        }
        label={
          course.recommended ? (
            <>
              {title}{" "}
              <Tag tone="accent">
                {t("courses.finder.condition.recommended")}
              </Tag>
            </>
          ) : (
            title
          )
        }
        description={[
          course.code,
          courseQuarters(course, row).join(" "),
          row && scheduleText(row.course),
          statusText(course, row),
        ]
          .filter(Boolean)
          .join(" · ")}
      />
      {choosesClass(course) && (
        <Select
          aria-label={t("courses.required.class", {
            title: course.title,
          })}
          value={row?.course.id ?? null}
          placeholder={t("courses.required.chooseClass")}
          disabled={saving}
          // Picking a class ticks its course, unless it waits to replace
          // the group's trial.
          onChange={(classId) =>
            choose(
              course.code,
              replaced ? { classId } : { classId, on: true },
              group,
            )
          }
          data={course.classes.map(({ course: entry }) => ({
            value: entry.id,
            label: classLabel(entry),
          }))}
        />
      )}
      {swap?.trial && row && (
        <UiButton
          type="button"
          className="button"
          disabled={saving}
          onClick={() => changeClass(swap.trial!, swap.title, row.course)}
        >
          {swap === course
            ? t("courses.required.changeTo")
            : t("courses.required.replace", { title: swap.title })}
        </UiButton>
      )}
      {(course.status === "open" || course.status === "needsChange") &&
        row &&
        row.clashes.length > 0 && (
          <small className="requiredClash">{clashText(row.clashes)}</small>
        )}
    </li>
  );
}
