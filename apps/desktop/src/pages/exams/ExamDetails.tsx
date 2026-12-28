import { BookOpen, CalendarClock } from "lucide-react";
import { PlaceButton } from "../../components/courses/PlaceButton";
import { examKindLabel } from "../../components/exams/ExamCards";
import { ExamEditor } from "../../components/exams/ExamEditor";
import { TitleRow } from "../../components/TitleRow";
import { EmptyState } from "@mantine/core";
import { t } from "../../i18n";
import type { ExamView } from "../../generated/persistence";
import clsx from "clsx";
import styles from "./exams-page.module.scss";
import titleRow from "../../components/title-row.module.scss";

/** The chosen exam's schedule and course link, beside the list. It stays
 * mounted under an open paper, so an edit in progress survives reading one. */
export function ExamDetails({
  exam,
  hidden,
  entering,
  onEntered,
  onRemoved,
  openLecture,
}: {
  exam?: ExamView;
  /** A paper is open in its place. */
  hidden: boolean;
  /** Chosen from the list just now: only this pane moves. */
  entering: boolean;
  onEntered: () => void;
  onRemoved: () => void;
  openLecture: (courseId: string) => void;
}) {
  const courseId = exam?.courseId;
  return (
    <div
      className={clsx(styles.myExamDetails, entering && styles.entering)}
      hidden={hidden}
      onAnimationEnd={(event) => {
        if (event.target === event.currentTarget) onEntered();
      }}
    >
      <TitleRow className={styles.myExamHeader}>
        {exam && (
          <>
            <h1>{exam.title || exam.code}</h1>
            <small>
              {exam.code} · {exam.term.replace("-", " ")} ·{" "}
              {examKindLabel(exam)}
            </small>
            <span className={titleRow.titleRowSpacer} />
            {courseId && (
              <PlaceButton
                icon={BookOpen}
                label={t("common.lectures")}
                title={t("courses.openInLectures")}
                open={() => openLecture(courseId)}
              />
            )}
          </>
        )}
      </TitleRow>
      {exam ? (
        <ExamEditor key={exam.key} exam={exam} onRemoved={onRemoved} />
      ) : (
        <EmptyState
          icon={<CalendarClock />}
          description={t("lectures.selectAnExamToEdit")}
        />
      )}
    </div>
  );
}
