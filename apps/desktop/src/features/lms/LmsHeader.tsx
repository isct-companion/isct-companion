import type { ReactNode } from "react";
import { CalendarDays, Files, FileText, Globe } from "lucide-react";
import { PlaceButton } from "../courses/PlaceButton";
import { TitleRow } from "../../components/TitleRow";
import { Button, Loader, Tooltip, Group } from "@mantine/core";
import { t } from "../../i18n";
import { shownDate } from "../../lib/civil-date";
import type { Course, Workspace } from "../../lib/model";
import { ageText } from "../sync/sync-text";
import { LmsIcon } from "./LmsIcon";
import { useSyncProgress } from "../../stores/sync";
import type { CourseEntry } from "./course-entry";
import type { OpenedContent } from "./reading-state";
import type { CourseView } from "./use-course-view";
import type { useLmsReader } from "./use-lms-reader";
import styles from "./lms.module.scss";

/** What Core reads for one course page. */
const COURSE_RUNS = ["lms.course", "lms.assign"];

/** The course's name and its own actions: its pages, class dates, past exams
 * and refreshing it. */
export function LmsHeader({
  course,
  entry,
  start,
  lmsPage,
  syllabus,
  opened,
  reader: { open, openPage },
  aligning,
  alignDates,
  openPastExams,
  restoreTimetable,
  lmsCourseId,
  refresh,
  updatedAt,
  now,
  locale,
}: {
  course: Course;
  entry: CourseEntry;
  start?: ReactNode;
  lmsPage?: string | null;
  syllabus?: string | null;
  opened?: OpenedContent;
  reader: Pick<ReturnType<typeof useLmsReader>, "open" | "openPage">;
  aligning: boolean;
  alignDates?: () => void;
  openPastExams?: () => void;
  restoreTimetable?: () => void;
  lmsCourseId?: string;
  refresh?: () => void;
  updatedAt?: string | null;
  now: CourseView["now"];
  locale: Workspace["settings"]["locale"];
}) {
  // A course that is not on LMS has no runs; no run has an empty scope.
  const progress = useSyncProgress(COURSE_RUNS, lmsCourseId ?? "");
  const selected = opened?.id;
  const readingLms = opened?.kind === "official";
  return (
    <TitleRow className={styles.lmsWorkspaceHeader}>
      {start}
      <div className={styles.lmsCourseIdentity}>
        <h1 title={course.title}>{course.title}</h1>
        <small>{course.code}</small>
      </div>
      {/* The course's own actions, on the title row's right. */}
      <Group gap="space1" wrap="nowrap" className={styles.lmsHeaderActions}>
        {entry.date && (
          <span className={styles.lmsEntryTime}>
            {shownDate(entry.date)}{" "}
            {entry.startTime && `· ${entry.startTime}–${entry.endTime}`}
          </span>
        )}
        {lmsPage && (
          <PlaceButton
            icon={Globe}
            label="LMS"
            title={t("courses.openLms")}
            pressed={selected === `official:${lmsPage}`}
            open={() =>
              openPage({ site: "science-lms", url: lmsPage }, course.title)
            }
          />
        )}
        {syllabus && (
          <PlaceButton
            icon={FileText}
            label={t("common.syllabus")}
            pressed={selected === "syllabus"}
            open={() =>
              open({
                id: "syllabus",
                title: t("common.syllabus"),
                kind: "syllabus",
                url: syllabus,
              })
            }
          />
        )}
        {alignDates && (
          <PlaceButton
            icon={CalendarDays}
            label={t("lessonDates.title")}
            pressed={aligning}
            open={alignDates}
          />
        )}
        {openPastExams && (
          <PlaceButton
            icon={Files}
            label={t("examShare.title")}
            title={t("examShare.openCourse")}
            open={openPastExams}
          />
        )}
        {restoreTimetable && (
          <Button variant="subtle" onClick={restoreTimetable}>
            {t("courses.restoreHiddenLmsQuarters")}
          </Button>
        )}
        {(progress != null || refresh) && (
          <div className={styles.lmsPullControls}>
            {progress != null && (
              // Local data stays on screen; the whole course switches when
              // Core commits it.
              <span className={styles.syncPageStatus} role="status">
                <Loader />
                {updatedAt
                  ? `${t("lms.showingDataFromAge", {
                      age: ageText(updatedAt, now, locale),
                    })} · `
                  : null}
                {progress.total !== null
                  ? t("lms.updatingThisCourseDoneTotal", {
                      done: progress.done,
                      total: progress.total,
                    })
                  : t("lms.updatingThisCourse")}
              </span>
            )}
            {refresh && (
              <Tooltip label={t("common.refreshNow")}>
                <Button
                  variant="subtle"
                  color="muted"
                  className={styles.lmsPullRefresh}
                  aria-label={t("common.refreshNow")}
                  disabled={progress != null || readingLms}
                  onClick={refresh}
                >
                  <LmsIcon name="refresh" />
                </Button>
              </Tooltip>
            )}
          </div>
        )}
      </Group>
    </TitleRow>
  );
}
