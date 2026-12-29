import { useEffect, useState } from "react";
import {
  Button,
  EmptyState,
  ErrorBanner,
  NumberInput,
  SegmentedControl,
  Skeleton,
} from "../../components/ui";
import { notify } from "../../components/notifications/notify";
import { YearQuarterPicker } from "../../components/courses/YearQuarterPicker";
import { t } from "../../i18n";
import type { TermId } from "../../lib/model";
import type { ReviewDraft, TakenCourse } from "../../generated/persistence";
import type { FormTarget } from "./ReviewFormDialog";
import type { Quick, useQuickAnswers } from "./quick-answers";
import type { SubjectTarget } from "./SubjectPane";
import { reviewCall, tagLabel } from "./reviews";

/** "Review my courses": the courses the person took in a quarter, each with a
 * quick recommend and score; Send all sends every touched row of any quarter
 * at once. */
export function TakenPane({
  ready,
  identityGone,
  openForm,
  openSubject,
  generation,
  answers,
  sent,
}: {
  ready?: boolean;
  /** This device has no identity any more: the pane closes. */
  identityGone: () => void;
  openForm: (target: FormTarget) => void;
  openSubject: (target: SubjectTarget) => void;
  generation: number;
  answers: ReturnType<typeof useQuickAnswers>;
  sent: () => void;
}) {
  const { quick, setQuick, term, setTerm, sending, setSending } = answers;
  const [courses, setCourses] = useState<TakenCourse[]>();
  const [quickTags, setQuickTags] = useState<string[]>([]);
  const [failed, setFailed] = useState(false);
  const load = async () => {
    setFailed(false);
    const answer = await reviewCall({ kind: "taken" });
    if (answer?.kind === "taken") {
      if (answer.needsIdentity) return identityGone();
      setCourses(answer.courses);
      // Reviewed meanwhile, a row has nothing to send.
      const open = answer.courses.filter((course) => course.quick);
      setQuick((all) =>
        Object.fromEntries(
          open.flatMap(({ courseId }) =>
            all[courseId] ? [[courseId, all[courseId]]] : [],
          ),
        ),
      );
      setTerm((shown) => shown ?? answer.term ?? undefined);
      setQuickTags(answer.quick);
    } else setFailed(true);
  };
  useEffect(() => {
    void load();
  }, [generation]);
  if (!courses)
    return failed ? (
      <ErrorBanner onRetry={() => void load()}>
        {t("courseReviews.loadFailed")}
      </ErrorBanner>
    ) : (
      <Skeleton count={6} />
    );
  if (!courses.length || !term)
    return <EmptyState compact>{t("courseReviews.noTaken")}</EmptyState>;
  const terms = [...new Set(courses.map((course) => course.term))].sort();
  const drafts: ReviewDraft[] = courses.flatMap((course) => {
    const row = course.quick ? quick[course.courseId] : undefined;
    if (!row || (!row.tag && row.score === "")) return [];
    return [
      {
        ...course.draft,
        tags: row.tag ? [row.tag] : [],
        score: row.score === "" ? null : Number(row.score),
      },
    ];
  });
  const valid = drafts.every(
    ({ score }) =>
      score === null || (Number.isInteger(score) && score >= 0 && score <= 100),
  );
  const set = (course: TakenCourse, patch: Partial<Quick>) =>
    setQuick((all) => ({
      ...all,
      [course.courseId]: {
        ...(all[course.courseId] ?? { tag: "", score: "" }),
        ...patch,
      },
    }));
  const submit = async () => {
    setSending(true);
    const answer = await reviewCall({
      kind: "submit",
      drafts,
      acceptTerms: false,
    });
    setSending(false);
    // One was refused; the others went, and their rows are read again.
    if (!answer) return sent();
    notify.info(t("courseReviews.submitted"));
    setQuick({});
    sent();
  };
  return (
    <div className="scroll reviewPane">
      <header className="reviewHeader">
        <h2>{t("courseReviews.reviewTaken")}</h2>
      </header>
      <YearQuarterPicker
        terms={terms as TermId[]}
        selected={term as TermId}
        onSelect={setTerm}
      />
      <ul className="reviewTaken">
        {courses
          .filter((course) => course.term === term)
          .map((course) => {
            const { subject } = course;
            const row = quick[course.courseId] ?? { tag: "", score: "" };
            const target = { subject, courseId: course.courseId };
            return (
              <li key={course.courseId}>
                <span className="reviewTakenTitle">
                  {subject ? (
                    <button type="button" onClick={() => openSubject(target)}>
                      {course.title}
                    </button>
                  ) : (
                    <b>{course.title}</b>
                  )}
                  <small>{course.teachers.join(" / ")}</small>
                </span>
                {course.quick && (
                  <>
                    <SegmentedControl
                      size="xs"
                      allowDeselect
                      disabled={!ready || sending}
                      value={row.tag}
                      onChange={(tag) => set(course, { tag })}
                      data={quickTags.map((tag) => ({
                        value: tag,
                        label: tagLabel(tag),
                      }))}
                    />
                    <NumberInput
                      className="reviewTakenScore"
                      size="xs"
                      aria-label={t("courseReviews.score")}
                      placeholder="0–100"
                      min={0}
                      max={100}
                      step={1}
                      disabled={!ready || sending}
                      value={row.score}
                      onChange={(score) => set(course, { score })}
                    />
                    {course.ownScore !== null && row.score === "" && (
                      <Button
                        variant="subtle"
                        size="compact-sm"
                        disabled={!ready || sending}
                        onClick={() =>
                          set(course, {
                            score: course.ownScore ?? "",
                          })
                        }
                      >
                        {t("courseReviews.useOwnScore", {
                          score: course.ownScore,
                        })}
                      </Button>
                    )}
                  </>
                )}
                {subject && (
                  <Button
                    variant="subtle"
                    size="compact-sm"
                    disabled={!ready || sending}
                    onClick={() => openForm(target)}
                  >
                    {t(
                      course.reviewed
                        ? "courseReviews.edit"
                        : "courseReviews.write",
                    )}
                  </Button>
                )}
              </li>
            );
          })}
      </ul>
      <div className="reviewActions">
        <Button
          loading={sending}
          disabled={!ready || !drafts.length || !valid}
          onClick={() => void submit()}
        >
          {t("courseReviews.submitAll")}
          {drafts.length > 0 && ` (${drafts.length})`}
        </Button>
      </div>
    </div>
  );
}
