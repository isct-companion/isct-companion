import { useState } from "react";
import { KeptPage } from "../../app/KeptPage";
import { SegmentedControl } from "../../components/ui";
import { t } from "../../i18n";
import type { TermId } from "../../lib/model";
import { PastExams } from "../past-exams/PastExamsPage";
import { MyExams, type ExamEntry } from "./MyExams";

const views = ["exams", "pastExams"] as const;
type View = (typeof views)[number];

/** Exams: the person's own exams and past papers, one switch apart. Each view
 * keeps its state while the other is shown. */
export function Exams({
  active,
  term,
  examEntry,
  examCourse,
  openExam,
  openLecture,
  openPastExams,
}: {
  active: boolean;
  /** The current quarter, where the person's exams start. */
  term: TermId;
  /** An exam the address names. */
  examEntry: ExamEntry | null;
  /** A course opened at its past exams, anew for each key. */
  examCourse: { courseId: string; key: string } | null;
  openExam: (key: string, term: string) => void;
  openLecture: (courseId: string) => void;
  openPastExams?: (courseId: string) => void;
}) {
  const [view, setView] = useState<View>("exams");
  // Each new entrance shows its own view; the switch rules until the next.
  const asked = examCourse
    ? `course:${examCourse.key}`
    : examEntry
      ? `exam:${examEntry.request}`
      : undefined;
  const [opened, setOpened] = useState<string>();
  if (asked !== opened) {
    setOpened(asked);
    if (asked) setView(examCourse ? "pastExams" : "exams");
  }
  const viewSwitch = (
    <SegmentedControl
      size="xs"
      className="examViews"
      aria-label={t("common.exams")}
      value={view}
      onChange={(next) => setView(next as View)}
      data={[
        { value: "exams", label: t("lectures.myExams") },
        { value: "pastExams", label: t("examShare.title") },
      ]}
    />
  );
  return (
    <>
      <KeptPage visible={view === "exams"}>
        <MyExams
          active={active && view === "exams"}
          term={term}
          entry={examEntry}
          viewSwitch={viewSwitch}
          openExam={openExam}
          openLecture={openLecture}
          openPastExams={openPastExams}
        />
      </KeptPage>
      <KeptPage visible={view === "pastExams"}>
        <PastExams
          key={examCourse?.key}
          active={active && view === "pastExams"}
          courseId={examCourse?.courseId}
          viewSwitch={viewSwitch}
        />
      </KeptPage>
    </>
  );
}
