import {
  Badge,
  Box,
  Button,
  EmptyState,
  Group,
  NavLink,
  Text,
} from "@mantine/core";
import { CalendarDays } from "lucide-react";
import { CourseMark } from "../../features/courses/CourseRow";
import { dayShort } from "../../features/timetable/timetable";
import type { CourseConflict } from "../../generated/persistence";
import { t } from "../../i18n";
import type { Course } from "../../lib/model";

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
      <Box
        flex={1}
        mih={0}
        px="space4"
        py="space3"
        style={{ overflowY: "auto" }}
      >
        {courses.length === 0 && (
          <EmptyState
            icon={<CalendarDays />}
            description={t("lectures.noCoursesThisTermYet")}
          />
        )}
        {listed.map((course) => (
          <NavLink
            component="button"
            type="button"
            data-roster-row
            key={course.id}
            style={{ "--course": course.color } as React.CSSProperties}
            // Planned only: an outline, as the timetable draws it.
            leftSection={<CourseMark outlined={!enrolled.has(course.id)} />}
            label={course.title}
            description={`${meets(course)} · ${t("courses.creditTotal", { count: course.credits })}`}
            rightSection={
              <Group component="span" gap="space2">
                {clashing.has(course.id) && (
                  <Badge color="danger">{t("courses.timeConflict")}</Badge>
                )}
                {!enrolled.has(course.id) && (
                  <Badge variant="outline">{t("timetable.planned")}</Badge>
                )}
              </Group>
            }
            onClick={() => open(course.id)}
          />
        ))}
      </Box>
      {register && (
        <Group component="footer" variant="foot">
          <Text size="sm" c="muted" me="auto">
            {planned > 0 && t("courses.plannedCount", { count: planned })}
          </Text>
          <Button
            variant={planned > 0 ? "filled" : "light"}
            title={t("courses.openWebRegistrationWithThis")}
            onClick={register}
          >
            {t("courses.register")}
          </Button>
        </Group>
      )}
    </>
  );
}
