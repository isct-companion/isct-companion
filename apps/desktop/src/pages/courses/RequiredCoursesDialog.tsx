import { useState } from "react";
import {
  Checkbox,
  ErrorBanner,
  Modal,
  SegmentedControl,
  Select,
  UiButton,
} from "../../components/ui";
import { t } from "../../i18n";
import type {
  FinderRowView,
  RequiredCourse,
  RequiredCourses,
} from "../../generated/persistence";
import { useSubmissionGuard } from "../../components/use-submission-guard";
import { creditCount, termYear } from "../../lib/academic";
import type { FinderCourse } from "../../lib/course-query";
import type { TermId } from "../../lib/model";
import { requiredCourses } from "../../platform/finder-query";
import { useCoreView } from "../../platform/view-query";
import { OfficialLink } from "../../components/ExternalLink";
import { BorrowedCatalog } from "./FinderParts";
import { RequiredCourseItem } from "./RequiredCourseItem";
import { useRequiredChoices } from "./useRequiredChoices";

const levelLabel = (level: number) => {
  switch (level) {
    case 200:
      return t("courses.required.level.200");
    case 300:
      return t("courses.required.level.300");
    default:
      return t("courses.required.level.other", { level });
  }
};

const selectAllState = (
  ticked: number,
  total: number,
): boolean | "indeterminate" => {
  if (ticked === 0) return false;
  if (ticked === total) return true;
  return "indeterminate";
};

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
  const { busy: saving, error, run } = useSubmissionGuard();
  const query = useCoreView<RequiredCourses>(
    ["requiredCourses", term, department, level],
    () => requiredCourses({ term, department, level }),
  );
  const view = query.value;
  const { choose, chosenClass, included, suggested, ticked, selectAll, rows } =
    useRequiredChoices(view);

  const submit = () =>
    void run(async () => {
      await add(rows);
      close();
    });

  const renderItem = (course: RequiredCourse, group?: RequiredCourse[]) => (
    <RequiredCourseItem
      key={course.code}
      course={course}
      group={group}
      row={chosenClass(course)}
      checked={included(course, group)}
      saving={saving}
      choose={choose}
      changeClass={changeClass}
    />
  );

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
            checked={selectAllState(ticked, suggested.length)}
            disabled={saving}
            onCheckedChange={() => selectAll(ticked < suggested.length)}
            label={t("courses.required.selectAll", {
              selected: ticked,
              total: suggested.length,
            })}
          />
        )}
        <ul aria-busy={query.pending}>
          {view?.courses.map((course) => renderItem(course))}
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
              {view.electives.map((course) => renderItem(course))}
            </ul>
          </section>
        )}
        {view?.groups.map((group) => (
          <section key={group.kind} className="requiredSection">
            <h3>{t(`courses.required.group.${group.kind}`)}</h3>
            <p className="requiredNote">{t("courses.required.groupHint")}</p>
            <ul aria-busy={query.pending}>
              {group.courses.map((course) => renderItem(course, group.courses))}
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
