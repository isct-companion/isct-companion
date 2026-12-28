import { Button, Card, Group, Stack, Text } from "@mantine/core";
import { Modal } from "../../components/ui";
import { useState } from "react";
import type { ExamView } from "../../generated/persistence";
import { ExamEditor } from "./ExamEditor";
import { t } from "../../i18n";
import { shownDate } from "../../lib/civil-date";
import { CourseMark } from "../courses/CourseRow";
import styles from "./exams.module.scss";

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

export function ExamCards({ exams }: { exams: ExamView[] }) {
  // The key, not a copy: an editor left open shows the exam as it is now.
  const [editingKey, setEditingKey] = useState<string | null>(null);
  const editing = exams.find((exam) => exam.key === editingKey);
  return (
    <Stack gap="space5" miw={0}>
      {exams.map((exam) => (
        <Card
          component="article"
          key={exam.key}
          padding="space6"
          className={styles.examCard}
          data-kind={exam.kind}
          style={{ "--course": exam.color } as React.CSSProperties}
        >
          <Group gap="space4" wrap="nowrap">
            <CourseMark />
            <Text size="xs" c="muted" flex={1}>
              {examKindLabel(exam)}
              {exam.status === "cancelled"
                ? ` · ${t("exam.status.cancelled")}`
                : ""}
              {exam.conflict && (
                <Text component="span" inherit c="warn" fw={700}>
                  {" · "}
                  {examConflictLabel(exam)}
                </Text>
              )}
            </Text>
            <Button variant="subtle" onClick={() => setEditingKey(exam.key)}>
              {t("common.edit")}
            </Button>
          </Group>
          <Text fw={600}>{exam.title || exam.code}</Text>
          <Text size="xs" c="muted">
            {exam.code}
            {!exam.courseId ? ` · ${t("common.notLinked")}` : ""}
            {exam.edited ? ` · ${t("exam.edited")}` : ""}
          </Text>
          <Text component="time" size="sm" dateTime={exam.date}>
            {examWhen(exam)}
          </Text>
          {exam.roomLabel && (
            <Text size="xs" c="muted">
              {exam.roomLabel}
            </Text>
          )}
          {exam.notes && (
            <Text size="xs" c="muted">
              {exam.notes}
            </Text>
          )}
        </Card>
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
