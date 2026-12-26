import { useState } from "react";
import { SegmentedControl } from "../../components/ui";
import { KeptPage } from "../../app/KeptPage";
import { t } from "../../i18n";
import { PastExams } from "../past-exams/PastExamsPage";
import { CourseReviews } from "./CourseReviewsPage";

type CourseInfoView = "pastExams" | "reviews";
const views: CourseInfoView[] = ["pastExams", "reviews"];

/** Course Info: the past exams and the course reviews, one switch apart.
 * Each view keeps its state while the other is shown. */
export function CourseInfo({
  active,
  examCourseId,
}: {
  active: boolean;
  /** A course opened from elsewhere at its past exams. */
  examCourseId?: string;
}) {
  const [view, setView] = useState<CourseInfoView>("pastExams");
  const [reviewsShown, setReviewsShown] = useState(false);
  const viewSwitch = (
    <SegmentedControl
      className="courseInfoSwitch"
      aria-label={t("courseInfo.title")}
      value={view}
      onChange={(next) => {
        setView(next as CourseInfoView);
        if (next === "reviews") setReviewsShown(true);
      }}
      data={views.map((value) => ({
        value,
        label: t(`courseInfo.${value}`),
      }))}
    />
  );
  return (
    <>
      <KeptPage visible={view === "pastExams"}>
        <PastExams
          active={active && view === "pastExams"}
          courseId={examCourseId}
          viewSwitch={viewSwitch}
        />
      </KeptPage>
      {reviewsShown && (
        <KeptPage visible={view === "reviews"}>
          <CourseReviews
            active={active && view === "reviews"}
            viewSwitch={viewSwitch}
          />
        </KeptPage>
      )}
    </>
  );
}
