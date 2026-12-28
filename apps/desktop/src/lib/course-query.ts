/** Finder contracts are generated from Core alongside the persistence protocol. */
export type {
  FinderCourse,
  FinderRowView,
  Condition,
  Factor,
  Suggestion,
} from "../generated/persistence";
import type {
  Condition,
  FinderClash,
  FinderCourse,
} from "../generated/persistence";
import { t, type MessageKey } from "../i18n";
import { termQuarter } from "./academic";

type ConditionType = Condition["type"];
/** Weekday kanji by ISO day (1 = 月), as 教務 and the syllabus write slots. */
export const DAYS = ["月", "火", "水", "木", "金", "土", "日"] as const;
export const LOCAL_TYPES = new Set<ConditionType>(["free"]);

/** "Clashes with 4Q Databases +1": the first one by name, its quarter only
 * when that is not the one on screen. */
export const clashText = ([first, ...rest]: FinderClash[]) => {
  if (!first) return "";
  const title = [first.termId && termQuarter(first.termId), first.title]
    .filter(Boolean)
    .join(" ");
  return rest.length
    ? t("courses.clashesWithMore", { title, more: rest.length })
    : t("courses.clashesWith", { title });
};

/** How a schedule that is not a weekly slot reads. */
const SCHEDULE_KIND: Record<string, MessageKey> = {
  intensive: "courses.finder.scheduleIntensive",
  seminar: "courses.finder.scheduleSeminar",
  internship: "courses.finder.scheduleInternship",
  tba: "courses.finder.scheduleTba",
  "on-demand": "courses.finder.scheduleOnDemand",
};

/** Its weekly slots as the syllabus writes them: `月3-4 木3-4`. */
// `DAYS` is the syllabus's own day notation (月火水…), a data format the
// finder query also parses, so weekly slots keep it in every language.
export function scheduleText(course: FinderCourse) {
  return (
    course.schedule
      .map((s) =>
        s.kind === "weekly" && s.day && s.periods
          ? `${DAYS[s.day - 1] ?? s.day}${s.periods[0]}-${s.periods[1]}`
          : SCHEDULE_KIND[s.kind]
            ? t(SCHEDULE_KIND[s.kind])
            : s.kind,
      )
      .join(" ") || "—"
  );
}

/** One class among those of its course. The title tells E from J, which share
 * a code and often a slot. */
export const classLabel = (course: FinderCourse) =>
  [
    course.title,
    `${course.quarters.join(" ")} ${scheduleText(course)}`,
    course.instructors[0],
  ]
    .filter(Boolean)
    .join(" · ");
