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
import { NeedIdentity } from "./NeedIdentity";
import type { SubjectTarget } from "./SubjectPane";
import { reviewCall, tagLabel } from "./reviews";

/** What the person set on one course's row. */
type Quick = { tag: string; score: number | string };

/** "Review my courses": the courses the person took in a quarter, each with a
 * quick recommend and score; Send all sends every touched row of any quarter
 * at once. */
export function TakenPane({
  ready,
  openSettings,
  openForm,
  openSubject,
  generation,
  sent,
}: {
  ready?: boolean;
  openSettings: () => void;
  openForm: (target: FormTarget) => void;
  openSubject: (target: SubjectTarget) => void;
  generation: number;
  sent: () => void;
}) {
  const [courses, setCourses] = useState<TakenCourse[]>();
  const [term, setTerm] = useState<string>();
  const [quickTags, setQuickTags] = useState<string[]>([]);
  const [failed, setFailed] = useState(false);
  const [quick, setQuick] = useState<Record<string, Quick>>({});
  const [sending, setSending] = useState(false);
  const load = async () => {
    setFailed(false);
    const answer = await reviewCall({ kind: "taken" });
    if (answer?.kind === "taken") {
      setCourses(answer.courses);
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
        {t("examShare.loadFailed")}
      </ErrorBanner>
    ) : (
      <Skeleton count={6} />
    );
  if (!courses.length || !term)
    return <EmptyState compact>{t("courseReviews.noTaken")}</EmptyState>;
  const terms = [...new Set(courses.map((course) => course.term))].sort();
  const drafts: ReviewDraft[] = courses.flatMap((course) => {
    const row = quick[course.courseId];
    if (!course.subject || !row || (!row.tag && row.score === "")) return [];
    return [
      {
        ...course.draft,
        tags: row.tag ? [row.tag] : [],
        score: row.score === "" ? null : Number(row.score),
      },
    ];
  });
  const valid = Object.values(quick).every(
    ({ score }) =>
      score === "" ||
      (typeof score === "number" &&
        Number.isInteger(score) &&
        score >= 0 &&
        score <= 100),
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
      kind: "submitQuick",
      drafts,
    });
    setSending(false);
    if (!answer) return;
    notify.info(t("courseReviews.submitted"));
    setQuick({});
    sent();
  };
  return (
    <div className="scroll reviewPane">
      <header className="reviewHeader">
        <h2>{t("courseReviews.reviewTaken")}</h2>
      </header>
      {ready === false && <NeedIdentity openSettings={openSettings} />}
      <YearQuarterPicker
        terms={terms as TermId[]}
        selected={term as TermId}
        onSelect={setTerm}
      />
      <ul className="reviewTaken">
        {courses
          .filter((course) => course.term === term)
          .map((course) => {
            const row = quick[course.courseId] ?? { tag: "", score: "" };
            const target = {
              subject: course.subject,
              courseId: course.courseId,
            };
            return (
              <li key={course.courseId}>
                <span className="reviewTakenTitle">
                  {course.subject ? (
                    <button type="button" onClick={() => openSubject(target)}>
                      {course.title}
                    </button>
                  ) : (
                    <b>{course.title}</b>
                  )}
                  <small>{course.teachers.join(" / ")}</small>
                </span>
                {!course.subject ? null : course.reviewed ? (
                  <Button
                    variant="subtle"
                    size="compact-sm"
                    disabled={!ready}
                    onClick={() => openForm(target)}
                  >
                    {t("courseReviews.edit")}
                  </Button>
                ) : (
                  <>
                    <SegmentedControl
                      size="xs"
                      allowDeselect
                      disabled={!ready}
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
                      disabled={!ready}
                      value={row.score}
                      onChange={(score) => set(course, { score })}
                    />
                    {course.ownScore !== null && row.score === "" && (
                      <Button
                        variant="subtle"
                        size="compact-sm"
                        disabled={!ready}
                        onClick={() =>
                          set(course, { score: course.ownScore ?? "" })
                        }
                      >
                        {t("courseReviews.useOwnScore", {
                          score: course.ownScore,
                        })}
                      </Button>
                    )}
                    <Button
                      variant="subtle"
                      size="compact-sm"
                      disabled={!ready}
                      onClick={() => openForm(target)}
                    >
                      {t("courseReviews.write")}
                    </Button>
                  </>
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
