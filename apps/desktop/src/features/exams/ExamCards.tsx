import { Button, UnstyledButton, Stack } from "@mantine/core";
import { Modal } from "../../components/ui";
import { useState } from "react";
import type { ExamView } from "../../generated/persistence";
import { ExamEditor } from "./ExamEditor";
import { t } from "../../i18n";
import { shownDate } from "../../lib/civil-date";
import styles from "./exams.module.scss";
import clsx from "clsx";
import courseRows from "../courses/course-rows.module.scss";

/** A class the exam timetable lists in the exam period is not an exam. */
export const examKindLabel = (exam: Pick<ExamView, "kind">) =>
  t(
    exam.kind === "class"
      ? "exam.classInExamWeek"
      : exam.kind === "quiz"
        ? "common.quiz"
        : "common.exam",
  );

/** Why an exam needs the user's eye: the timetable moved past their edit. */
export const examConflictLabel = (exam: Pick<ExamView, "conflict">) =>
  exam.conflict &&
  t(
    exam.conflict.removed
      ? "exam.noLongerInThePublished"
      : "common.timetableChanged",
  );

/** "2026/12/08 · 10:45–12:25", or the date with "Time not announced". */
export const examWhen = (
  exam: Pick<ExamView, "date" | "startTime" | "endTime">,
) =>
  `${shownDate(exam.date)} · ${
    exam.startTime && exam.endTime
      ? `${exam.startTime}–${exam.endTime}`
      : t("exam.timeNotAnnounced")
  }`;

export function ExamCards({
  exams,
  open,
  openExam,
}: {
  exams: ExamView[];
  open?: (courseId: string) => void;
  openExam?: (key: string, term: string) => void;
}) {
  // The key, not a copy: an editor left open shows the exam as it is now.
  const [editingKey, setEditingKey] = useState<string | null>(null);
  const editing = exams.find((exam) => exam.key === editingKey);
  return (
    <Stack gap="space5" miw={0}>
      {exams.map((exam) => (
        <article
          key={exam.key}
          className={clsx(
            styles.examCard,
            exam.kind === "class" && styles.examWeekClass,
          )}
          style={{ "--course": exam.color } as React.CSSProperties}
        >
          <div className={styles.examCardHeading}>
            <span>
              {examKindLabel(exam)}
              {exam.status === "cancelled"
                ? ` · ${t("exam.status.cancelled")}`
                : ""}
              {exam.conflict && (
                <b className={courseRows.examConflictTag}>
                  {" · "}
                  {examConflictLabel(exam)}
                </b>
              )}
            </span>
            <Button
              variant="subtle"
              onClick={() => {
                setEditingKey(exam.key);
              }}
            >
              {t("common.edit")}
            </Button>
          </div>
          {openExam || (exam.courseId && open) ? (
            <UnstyledButton
              className={styles.examCourseLink}
              onClick={() =>
                openExam
                  ? openExam(exam.key, exam.term)
                  : exam.courseId && open?.(exam.courseId)
              }
            >
              {exam.title || exam.code}
            </UnstyledButton>
          ) : (
            <b>{exam.title || exam.code}</b>
          )}
          <small>
            {exam.code}
            {!exam.courseId ? ` · ${t("common.notLinked")}` : ""}
            {exam.edited ? ` · ${t("exam.edited")}` : ""}
          </small>
          <time dateTime={exam.date}>{examWhen(exam)}</time>
          {exam.roomLabel && <small>{exam.roomLabel}</small>}
          {exam.notes && <small>{exam.notes}</small>}
        </article>
      ))}
      <Modal
        opened={Boolean(editing)}
        onClose={() => setEditingKey(null)}
        title={t("exam.editExam")}
      >
        {editing && (
          <ExamEditor
            key={editing.key}
            exam={editing}
            onSaved={() => setEditingKey(null)}
            onRemoved={() => setEditingKey(null)}
          />
        )}
      </Modal>
    </Stack>
  );
}
