import { useState } from "react";
import { SegmentedControl } from "../../components/ui";
import { KeptPage } from "../../app/KeptPage";
import { t } from "../../i18n";
import { PastExams } from "../past-exams/PastExamsPage";
import { CourseReviews } from "./CourseReviewsPage";

export type CourseInfoView = "pastExams" | "reviews";
const views: CourseInfoView[] = ["pastExams", "reviews"];

/** A course opened from elsewhere, and the view it was opened in. */
export type CourseInfoEntry = { courseId: string; view: CourseInfoView };

/** Course Info: the past exams and the course reviews, one switch apart.
 * Each view keeps its state while the other is shown. */
export function CourseInfo({
  active,
  entry,
}: {
  active: boolean;
  entry?: CourseInfoEntry;
}) {
  const [view, setView] = useState<CourseInfoView>(entry?.view ?? "pastExams");
  // Past exams start their service only once first shown.
  const [pastExamsShown, setPastExamsShown] = useState(view === "pastExams");
  const viewSwitch = (
    <SegmentedControl
      className="courseInfoSwitch"
      aria-label={t("courseInfo.title")}
      value={view}
      onChange={(next) => {
        setView(next as CourseInfoView);
        if (next === "pastExams") setPastExamsShown(true);
      }}
      data={views.map((value) => ({
        value,
        label: t(`courseInfo.${value}`),
      }))}
    />
  );
  return (
    <>
      <KeptPage visible={view === "reviews"}>
        <CourseReviews
          active={active && view === "reviews"}
          courseId={entry?.view === "reviews" ? entry.courseId : undefined}
          viewSwitch={viewSwitch}
        />
      </KeptPage>
      {pastExamsShown && (
        <KeptPage visible={view === "pastExams"}>
          <PastExams
            active={active && view === "pastExams"}
            courseId={entry?.view === "pastExams" ? entry.courseId : undefined}
            viewSwitch={viewSwitch}
          />
        </KeptPage>
      )}
    </>
  );
}
