import { useState } from "react";
import {
  examConflictLabel,
  examKindLabel,
  examWhen,
} from "../../components/exams/ExamCards";
import { MoreToggle, Tag, UiButton } from "../../components/ui";
import type { ExamView } from "../../generated/persistence";
import { t } from "../../i18n";
import { relativeTimeUntil } from "../../i18n/locale";

/** Today shows the first three exams and folds the rest, on every platform
 * (iOS and Android TodayScreen). */
const FOLDED = 3;

/** The exams ahead, a row each; a row opens the exam, where it is edited. */
export function TodayExams({
  exams,
  today,
  locale,
  openExam,
}: {
  exams: readonly ExamView[];
  today: string;
  locale: string;
  openExam: (key: string, term: string) => void;
}) {
  const [expanded, setExpanded] = useState(false);
  if (!exams.length) return null;
  return (
    <section className="todaySection" aria-label={t("today.upcomingExams")}>
      <header>
        <h2>{t("today.upcomingExams")}</h2>
      </header>
      <div className="dueList">
        {(expanded ? exams : exams.slice(0, FOLDED)).map((exam) => {
          const days =
            exam.date === today
              ? t("common.today")
              : relativeTimeUntil(
                  `${exam.date}T00:00:00Z`,
                  `${today}T00:00:00Z`,
                  locale,
                );
          return (
            <div className="dueRow" key={exam.key}>
              <i style={{ background: exam.color }} />
              <UiButton
                className="dueAssignment"
                onClick={() => openExam(exam.key, exam.term)}
              >
                <span>
                  <b>{exam.title || exam.code}</b>
                  <small>
                    {[examWhen(exam), exam.roomLabel]
                      .filter(Boolean)
                      .join(" · ")}
                  </small>
                  {(exam.kind !== "exam" ||
                    exam.status === "cancelled" ||
                    exam.conflict) && (
                    <small>
                      {[
                        exam.kind !== "exam" && examKindLabel(exam),
                        exam.status === "cancelled" &&
                          t("exam.status.cancelled"),
                        examConflictLabel(exam),
                      ]
                        .filter(Boolean)
                        .join(" · ")}
                    </small>
                  )}
                </span>
                {days && <Tag tone="neutral">{days}</Tag>}
              </UiButton>
            </div>
          );
        })}
      </div>
      {exams.length > FOLDED && (
        <MoreToggle
          open={expanded}
          count={exams.length - FOLDED}
          onToggle={() => setExpanded((value) => !value)}
        />
      )}
    </section>
  );
}
