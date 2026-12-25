import { useState } from "react";
import {
  Checkbox,
  ErrorBanner,
  Modal,
  SegmentedControl,
  Select,
  Tag,
  UiButton,
} from "../../components/ui";
import { t, type MessageKey } from "../../i18n";
import type {
  FinderRowView,
  RequiredCourse,
  RequiredCourses,
  RequiredStatus,
} from "../../generated/persistence";
import { useSubmissionGuard } from "../../components/use-submission-guard";
import { creditCount, termYear, withTerms } from "../../lib/academic";
import {
  classLabel,
  clashText,
  scheduleText,
  type FinderCourse,
} from "../../lib/course-query";
import type { TermId } from "../../lib/model";
import { requiredCourses } from "../../platform/finder-query";
import { useCoreView } from "../../platform/view-query";
import { OfficialLink } from "../../components/ExternalLink";
import { BorrowedCatalog } from "./FinderParts";

type Choice = { on?: boolean; classId?: string };

const levelLabel = (level: number) =>
  level === 200
    ? t("courses.required.level.200")
    : level === 300
      ? t("courses.required.level.300")
      : t("courses.required.level.other", { level });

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
const statusText = (course: RequiredCourse, row?: FinderRowView) =>
  course.status === "planned" || course.status === "awaiting"
    ? withTerms(t(STATUS[course.status]), course.terms)
    : course.status !== "open"
      ? t(STATUS[course.status])
      : row && course.unready[row.course.id]
        ? t(`courses.required.${course.unready[row.course.id]}`)
        : "";

/** The quarters of the class to add, or of every class while none is
 * picked. */
const quarters = (course: RequiredCourse, row?: FinderRowView) =>
  row
    ? row.course.quarters
    : course.status === "open"
      ? [
          ...new Set(
            course.classes.flatMap(({ course: entry }) => entry.quarters),
          ),
        ].sort()
      : [];

/** A trial draft to change takes one of the year's classes; the rest pick
 * among theirs when there is more than one. */
const choosesClass = (course: RequiredCourse) =>
  course.status === "needsChange"
    ? course.classes.length > 0
    : course.status === "open" && course.classes.length > 1;

/** A group's trial to change: another of the group's courses takes its
 * place ("Replace"), and none is added beside it. */
const replacing = (group?: RequiredCourse[]) =>
  group?.find((other) => other.status === "needsChange" && other.trial);

/** A department's required courses, added to the year on screen at once, and
 * the rest of its table to choose among. Core picks the classes and says
 * which go in by default ("Select all" takes those); what is passed, planned
 * or held stays as it is, and an elective waits for the person's tick. A
 * trial draft its quarter's syllabus disagrees with changes class here. The
 * first year's courses come without a class, and picking one ticks the
 * course; of each 文系教養 group one course goes in, or replaces the
 * group's trial to change. */
export function RequiredCoursesDialog({
  term,
  close,
  add,
  changeClass,
  openWeb,
}: {
  term: TermId;
  close: () => void;
  add: (rows: FinderRowView[]) => Promise<unknown>;
  /** Swaps a trial draft (`RequiredCourse.trial`) for this class. */
  changeClass: (courseId: string, title: string, course: FinderCourse) => void;
  /** Opens the department's study guide, which states the credits it asks
   * for. */
  openWeb: (url: string) => void;
}) {
  const [department, setDepartment] = useState<string | null>(null);
  const [level, setLevel] = useState<number | null>(null);
  const [choices, setChoices] = useState<Record<string, Choice>>({});
  const { busy: saving, error, run } = useSubmissionGuard();
  const query = useCoreView<RequiredCourses>(
    ["requiredCourses", term, department, level],
    () => requiredCourses({ term, department, level }),
  );
  const view = query.value;
  const choose = (code: string, choice: Choice, group?: RequiredCourse[]) =>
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
    !replacing(group) &&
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
  const rows = [
    ...[...(view?.courses ?? []), ...(view?.electives ?? [])].filter((course) =>
      included(course),
    ),
    ...(view?.groups ?? []).flatMap((group) =>
      group.courses.filter((course) => included(course, group.courses)),
    ),
  ].flatMap((course) => chosenClass(course) ?? []);
  const submit = () =>
    void run(async () => {
      await add(rows);
      close();
    });
  /** One course of any list: ticked to add, with the class to add. */
  const item = (course: RequiredCourse, group?: RequiredCourse[]) => {
    const row = chosenClass(course);
    const title = row?.course.title ?? course.title;
    // A trial to change takes another class of its course, or in a group
    // another of its courses in its place, keeping its note.
    const replaced = replacing(group);
    const swap =
      course.status === "needsChange"
        ? course
        : course.status === "open"
          ? replaced
          : undefined;
    return (
      <li key={course.code}>
        <Checkbox
          checked={included(course, group)}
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
            quarters(course, row).join(" "),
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
  };
  const guideLink = view?.guide && (
    <>
      {" · "}
      <OfficialLink
        url={view.guide}
        label={t("courses.required.guide")}
        openWeb={openWeb}
      />
    </>
  );
  return (
    <Modal
      opened
      onClose={close}
      size="lg"
      title={t("courses.required.title", { year: termYear(term) })}
    >
      <div className="requiredCourses">
        {view && (
          <p className="requiredNote">
            <BorrowedCatalog
              year={termYear(term)}
              catalogYears={view.catalogYears}
            />
          </p>
        )}
        <div className="modalFields">
          <Select
            aria-label={t("settings.main.department")}
            placeholder={t("settings.main.department")}
            value={view?.department ?? null}
            onChange={(id) => {
              setDepartment(id);
              setLevel(null);
            }}
            data={(view?.departments ?? []).map((item) => ({
              value: item.id,
              label: item.name,
            }))}
          />
          {view && view.levels.length > 0 && (
            <SegmentedControl
              aria-label={t("courses.required.level")}
              value={String(view.level)}
              onChange={(value) => setLevel(Number(value))}
              data={view.levels.map((item) => ({
                value: String(item),
                label: levelLabel(item),
              }))}
            />
          )}
        </div>
        {(error || query.error) && (
          <ErrorBanner onRetry={error ? undefined : query.retry}>
            {error || query.error}
          </ErrorBanner>
        )}
        {view?.firstYear && (
          <p className="requiredNote">
            {t(`courses.required.firstYear.${view.firstYear.basis}`, {
              year: view.firstYear.year,
            })}
            {guideLink}
          </p>
        )}
        {view && !view.courses.length && !view.firstYear && (
          <p className="requiredNote">
            {view.department
              ? t("courses.required.none")
              : t("courses.required.chooseDepartment")}
          </p>
        )}
        {suggested.length > 0 && (
          <Checkbox
            checked={
              ticked === 0
                ? false
                : ticked === suggested.length
                  ? true
                  : "indeterminate"
            }
            disabled={saving}
            onCheckedChange={() => selectAll(ticked < suggested.length)}
            label={t("courses.required.selectAll", {
              selected: ticked,
              total: suggested.length,
            })}
          />
        )}
        <ul aria-busy={query.pending}>
          {view?.courses.map((course) => item(course))}
        </ul>
        {view && view.electives.length > 0 && (
          <section className="requiredSection">
            <h3>{t("courses.required.electives")}</h3>
            <p className="requiredNote">
              {t("courses.required.electivesHint")}
            </p>
            <p className="requiredNote">
              {t("courses.required.electiveCredits", {
                passed: creditCount(view.electivePassed),
                planned: creditCount(view.electivePlanned),
              })}
              {guideLink}
            </p>
            <ul aria-busy={query.pending}>
              {view.electives.map((course) => item(course))}
            </ul>
          </section>
        )}
        {view?.groups.map((group) => (
          <section key={group.kind} className="requiredSection">
            <h3>{t(`courses.required.group.${group.kind}`)}</h3>
            <p className="requiredNote">{t("courses.required.groupHint")}</p>
            <ul aria-busy={query.pending}>
              {group.courses.map((course) => item(course, group.courses))}
            </ul>
          </section>
        ))}
        <div className="sheetActions">
          <UiButton type="button" className="button" onClick={close}>
            {t("common.cancel")}
          </UiButton>
          <UiButton
            type="button"
            className="button primary"
            disabled={!rows.length || saving || query.pending}
            onClick={submit}
          >
            {t("courses.required.add", { count: rows.length })}
          </UiButton>
        </div>
      </div>
    </Modal>
  );
}
