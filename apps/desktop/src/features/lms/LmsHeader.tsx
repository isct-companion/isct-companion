import type { ReactNode } from "react";
import { CalendarDays, Files, Globe, MessageSquareText } from "lucide-react";
import { TitleRow } from "../../components/TitleRow";
import { Button, Tooltip } from "../../components/ui";
import { t } from "../../i18n";
import { shownDate } from "../../lib/civil-date";
import type { Course, Workspace } from "../../lib/model";
import { ageText } from "../../lib/sync-text";
import type { PageProgress } from "../../platform/sync";
import { LmsIcon } from "./LmsIcon";
import type { CourseEntry } from "./LmsWorkspace";
import type { OpenedContent } from "./reading-state";
import type { CourseView } from "./useCourseView";
import type { useLmsReader } from "./useLmsReader";

/** The course's name and its own actions: its pages, class dates, past
 * exams, reviews and refreshing it. */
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
  openCourseReviews,
  restoreTimetable,
  progress,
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
  openCourseReviews?: () => void;
  restoreTimetable?: () => void;
  progress?: PageProgress;
  refresh?: () => void;
  updatedAt?: string | null;
  now: CourseView["now"];
  locale: Workspace["settings"]["locale"];
}) {
  const selected = opened?.id;
  const readingLms = opened?.kind === "official";
  return (
    <TitleRow className="lmsWorkspaceHeader">
      {start}
      <div className="lmsCourseIdentity">
        <h1 title={course.title}>{course.title}</h1>
        <small>{course.code}</small>
      </div>
      {/* The course's own actions, on the title row's right. */}
      <div className="lmsHeaderActions">
        {entry.date && (
          <span className="lmsEntryTime">
            {shownDate(entry.date)}{" "}
            {entry.startTime && `· ${entry.startTime}–${entry.endTime}`}
          </span>
        )}
        {lmsPage && (
          <button
            type="button"
            className="lmsRefresh"
            aria-pressed={selected === `official:${lmsPage}`}
            onClick={() =>
              openPage({ site: "science-lms", url: lmsPage }, course.title)
            }
          >
            <Globe size={14} strokeWidth={1.75} aria-hidden /> LMS
          </button>
        )}
        {syllabus && (
          <button
            type="button"
            className="lmsRefresh"
            aria-pressed={selected === "syllabus"}
            onClick={() =>
              open({
                id: "syllabus",
                title: t("common.syllabus"),
                kind: "syllabus",
                url: syllabus,
              })
            }
          >
            <LmsIcon name="doc" size={14} /> {t("common.syllabus")}
          </button>
        )}
        {alignDates && (
          // The desktop has room for the words; the phones show the
          // calendar alone.
          <button
            type="button"
            className="lmsRefresh"
            aria-pressed={aligning}
            onClick={alignDates}
          >
            <CalendarDays size={14} strokeWidth={1.75} aria-hidden />{" "}
            {t("lessonDates.title")}
          </button>
        )}
        {openPastExams && (
          <button type="button" className="lmsRefresh" onClick={openPastExams}>
            {/* The sidebar's past-exams icon and name. */}
            <Files size={14} strokeWidth={1.75} aria-hidden />{" "}
            {t("examShare.title")}
          </button>
        )}
        {openCourseReviews && (
          <button
            type="button"
            className="lmsRefresh"
            onClick={openCourseReviews}
          >
            <MessageSquareText size={14} strokeWidth={1.75} aria-hidden />{" "}
            {t("courseInfo.reviews")}
          </button>
        )}
        {restoreTimetable && (
          <button
            type="button"
            className="lmsRefresh"
            onClick={restoreTimetable}
          >
            {t("courses.restoreHiddenLmsQuarters")}
          </button>
        )}
        {(progress != null || refresh) && (
          <div className="lmsPullControls">
            {progress != null && (
              // Local data stays on screen; the whole course switches when
              // Core commits it.
              <span className="syncPageStatus" role="status">
                <i className="schoolStatusSpinner" aria-hidden="true" />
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
                  className="lmsPullRefresh"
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
      </div>
    </TitleRow>
  );
}
