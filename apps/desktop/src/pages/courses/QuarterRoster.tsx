import { Button, EmptyState, Badge, UnstyledButton } from "@mantine/core";
import { CalendarDays } from "lucide-react";
import { dayShort } from "../../components/timetable/timetable";
import type { CourseConflict } from "../../generated/persistence";
import { t } from "../../i18n";
import type { Course } from "../../lib/model";
import styles from "./courses.module.scss";
import clsx from "clsx";

/** When a course meets, in the timetable's own terms: `Mon · Thu 3-4`. */
function meets(course: Course) {
  const slots = course.meetings.filter((meeting) => meeting.days.length);
  if (!slots.length) return t("timetable.intensiveUnscheduled");
  return slots
    .map(({ days, periods, startTime }) => {
      const at = periods.length
        ? `${Math.min(...periods)}-${Math.max(...periods)}`
        : startTime;
      return `${days.map((day) => t(dayShort[day - 1])).join(" · ")} ${at}`;
    })
    .join(", ");
}

/** The courses on the quarter's timetable, each opening its details. It
 * holds the side panel until a search takes it. */
export function QuarterRoster({
  courses,
  enrolledIds,
  conflicts,
  open,
  register,
}: {
  courses: readonly Course[];
  /** Core's enrolments in this quarter; any other course is only planned. */
  enrolledIds: readonly string[];
  conflicts: readonly CourseConflict[];
  open: (courseId: string) => void;
  /** Opens 教務Web registration with this quarter's courses queued. */
  register?: () => void;
}) {
  const enrolled = new Set(enrolledIds);
  const clashing = new Set(conflicts.map((conflict) => conflict.courseId));
  const planned = courses.filter((course) => !enrolled.has(course.id)).length;
  // Weekly classes, then those without a time, then what is only planned.
  const rank = (course: Course) =>
    !enrolled.has(course.id) ? 2 : course.meetings.length ? 0 : 1;
  const listed = [...courses].sort((a, b) => rank(a) - rank(b));
  return (
    <>
      <div className={styles.quarterRoster}>
        {courses.length === 0 && (
          <EmptyState
            icon={<CalendarDays />}
            description={t("lectures.noCoursesThisTermYet")}
          />
        )}
        {listed.map((course) => (
          <UnstyledButton
            key={course.id}
            className={clsx(
              styles.rosterRow,
              !enrolled.has(course.id) && styles.planned,
            )}
            style={{ "--course": course.color } as React.CSSProperties}
            onClick={() => open(course.id)}
          >
            <i aria-hidden />
            <b>{course.title}</b>
            <span>
              {clashing.has(course.id) && (
                <Badge color="danger">{t("courses.timeConflict")}</Badge>
              )}
              {!enrolled.has(course.id) && (
                <Badge variant="outline">{t("timetable.planned")}</Badge>
              )}
            </span>
            <small>
              {meets(course)} ·{" "}
              {t("courses.creditTotal", { count: course.credits })}
            </small>
          </UnstyledButton>
        ))}
      </div>
      {register && (
        <footer className={styles.finderFoot}>
          <span>
            {planned > 0 && t("courses.plannedCount", { count: planned })}
          </span>
          <Button
            size="xs"
            variant={planned > 0 ? "filled" : "light"}
            title={t("courses.openWebRegistrationWithThis")}
            onClick={register}
          >
            {t("courses.register")}
          </Button>
        </footer>
      )}
    </>
  );
}
