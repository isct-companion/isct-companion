import { Command } from "cmdk";
import { useEffect, useState } from "react";
import type {
  DeadlineCourse,
  DeadlineCourseOption,
  DeadlineCourseSearch as Found,
} from "../../generated/persistence";
import { t } from "../../i18n";
import { deadlineCourses } from "../../platform/finder-query";
import { UiSelect } from "../ui";

/** The course a deadline names: the person's own (`courseId`) or one of the
 * school catalog (`code`), with the title it shows under. */
export type DeadlineCourseChoice = {
  courseId?: string;
  code?: string;
  title: string;
};

/** The course choices for none and for searching further: no course id is
 * either word, and a catalog course's value starts with `catalog:`. */
const NO_COURSE = "none";
const OTHER_COURSE = "other";

/** A deadline's course field: none, this quarter's `courses`, the chosen one
 * when it is not among them, and 其他…, which opens the search under it. */
export function DeadlineCourseField({
  courses,
  value,
  onChange,
}: {
  courses: readonly DeadlineCourse[];
  value: DeadlineCourseChoice | undefined;
  onChange: (choice: DeadlineCourseChoice | undefined) => void;
}) {
  const [searching, setSearching] = useState(false);
  const key = value ? (value.courseId ?? `catalog:${value.code}`) : NO_COURSE;
  const pick = (choice: DeadlineCourseChoice | undefined) => {
    onChange(choice);
    setSearching(false);
  };
  return (
    <>
      <label className="field wide">
        <span>{t("assignments.course")}</span>
        <UiSelect
          value={searching ? OTHER_COURSE : key}
          data={[
            { value: NO_COURSE, label: t("assignments.noCourse") },
            ...courses.map((item) => ({
              value: item.courseId,
              label: item.title,
            })),
            // One found through 其他… stays listed once picked.
            ...(value &&
            !courses.some((item) => item.courseId === value.courseId)
              ? [{ value: key, label: value.title }]
              : []),
            { value: OTHER_COURSE, label: t("assignments.otherCourse") },
          ]}
          onChange={(next) => {
            if (next === OTHER_COURSE) setSearching(true);
            else if (next === NO_COURSE) pick(undefined);
            else if (next !== key) {
              const item = courses.find((choice) => choice.courseId === next);
              if (item) pick({ courseId: item.courseId, title: item.title });
            } else setSearching(false);
          }}
        />
      </label>
      {searching && (
        <div className="field wide">
          <DeadlineCourseSearch onPick={pick} />
        </div>
      )}
    </>
  );
}

/** 其他…: the person's courses of any quarter, then the school catalog's for
 * a class they sit in on, as Core finds them for the typed words. cmdk keeps
 * the keyboard and list semantics; Core does the matching, so its own
 * filter is off. */
export function DeadlineCourseSearch({
  onPick,
}: {
  onPick: (choice: DeadlineCourseChoice) => void;
}) {
  const [input, setInput] = useState("");
  const [found, setFound] = useState<Found>({ own: [], catalog: [] });
  useEffect(() => {
    let current = true;
    deadlineCourses(input).then(
      (next) => current && setFound(next),
      () => current && setFound({ own: [], catalog: [] }),
    );
    return () => {
      current = false;
    };
  }, [input]);
  const group = (heading: string, options: DeadlineCourseOption[]) =>
    options.length > 0 && (
      <Command.Group heading={heading}>
        {options.map((option) => (
          <Command.Item
            key={option.courseId ?? `catalog:${option.code}`}
            value={option.courseId ?? `catalog:${option.code}`}
            className="uiSelectOption deadlineCourseOption"
            onSelect={() =>
              onPick({
                courseId: option.courseId ?? undefined,
                code: option.courseId ? undefined : option.code,
                title: option.title,
              })
            }
          >
            <span>{option.title}</span>
            <small>
              {[option.code, option.term].filter(Boolean).join(" · ")}
            </small>
          </Command.Item>
        ))}
      </Command.Group>
    );
  return (
    <Command
      shouldFilter={false}
      className="uiSearchSelect deadlineCourseSearch"
    >
      <Command.Input
        autoFocus
        className="uiInput"
        value={input}
        onValueChange={setInput}
        placeholder={t("assignments.searchCourses")}
        aria-label={t("assignments.searchCourses")}
      />
      <Command.List>
        {input.trim() && (
          <Command.Empty className="uiSelectGroupLabel">
            {t("courses.notFound")}
          </Command.Empty>
        )}
        {group(t("assignments.myCourses"), found.own)}
        {group(t("assignments.schoolCatalog"), found.catalog)}
      </Command.List>
    </Command>
  );
}
