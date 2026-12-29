import type { ReactNode } from "react";
import { FileText, Globe } from "lucide-react";
import { PlaceButton } from "@app/features/courses/PlaceButton";
import { TitleRow } from "@app/components/TitleRow";
import { Button, Group, Loader, Text, VisuallyHidden } from "@mantine/core";
import { IconButton } from "@app/components/ui";
import { t } from "@app/i18n";
import { shownDate } from "@app/lib/civil-date";
import type { Course, Workspace } from "@app/lib/model";
import { ageText } from "@app/features/sync/sync-text";
import { LmsIcon } from "./LmsIcon";
import { useSyncProgress } from "@app/stores/sync";
import type { CourseEntry } from "./course-entry";
import type { OpenedContent } from "./reading-state";
import type { CourseView } from "./use-course-view";
import type { useLmsReader } from "./use-lms-reader";
import styles from "./lms.module.scss";

/** What Core reads for one course page. */
const COURSE_RUNS = ["lms.course", "lms.assign"];

/** The course's name, the pages it has at the school, and refreshing it. */
export function LmsHeader({
  course,
  entry,
  start,
  lmsPage,
  syllabus,
  opened,
  reader: { open, openPage },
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
  restoreTimetable?: () => void;
  lmsCourseId?: string;
  refresh?: () => void;
  updatedAt?: string | null;
  now: CourseView["now"];
  locale: Workspace["settings"]["locale"];
}) {
  // A course that is not on LMS has no runs; no run has an empty scope.
  const progress = useSyncProgress(COURSE_RUNS, lmsCourseId ?? "");
  const updating =
    progress &&
    [
      updatedAt &&
        t("lms.showingDataFromAge", { age: ageText(updatedAt, now, locale) }),
      progress.total !== null
        ? t("lms.updatingThisCourseDoneTotal", {
            done: progress.done,
            total: progress.total,
          })
        : t("lms.updatingThisCourse"),
    ]
      .filter(Boolean)
      .join(" · ");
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
      <Group gap="space1" wrap="nowrap" flex="none">
        {entry.date && (
          <Text size="sm" c="muted">
            {shownDate(entry.date)}{" "}
            {entry.startTime && `· ${entry.startTime}–${entry.endTime}`}
          </Text>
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
        {restoreTimetable && (
          <Button variant="subtle" onClick={restoreTimetable}>
            {t("courses.restoreHiddenLmsQuarters")}
          </Button>
        )}
        {/* Local data stays on screen while it is read again; the whole course
            switches when Core commits it. The button says how far that is. */}
        <VisuallyHidden role="status">{updating}</VisuallyHidden>
        {refresh && (
          <IconButton
            label={updating ?? t("common.refreshNow")}
            disabled={!updating && readingLms}
            // Not `disabled` while it runs: its tooltip is the progress.
            aria-disabled={updating ? true : undefined}
            onClick={updating ? undefined : refresh}
          >
            {updating ? <Loader size={14} /> : <LmsIcon name="refresh" />}
          </IconButton>
        )}
      </Group>
    </TitleRow>
  );
}
