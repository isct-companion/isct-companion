import { createElement, Fragment, type ComponentType } from "react";
import { matchRoutes, replace, type RouteObject } from "react-router";
import type { Course } from "../lib/model";
import type { Page, Section } from "../lib/route-contract";
import {
  sectionParent,
  sectionSupported,
  visibleSections,
  type SectionContext,
} from "../pages/settings/registry";

export const routePatterns = {
  home: "/home",
  timetable: "/timetable",
  lectures: "/lectures",
  exam: "/lectures/exams/:examTerm/:examKey",
  course: "/lectures/:courseId",
  assignment: "/lectures/:courseId/assignments/:aid",
  web: "/web",
  tools: "/tools",
  pastExams: "/past-exams",
  pastExamCourse: "/past-exams/course/:examCourseId",
  reviewCourse: "/past-exams/reviews/:reviewCourseId",
  settings: "/settings",
  section: "/settings/:section",
  about: "/about",
} as const;
const encode = encodeURIComponent;
export const paths = {
  home: () => routePatterns.home,
  timetable: () => routePatterns.timetable,
  exam: (key: string, term: string) =>
    `${routePatterns.lectures}/exams/${encode(term)}/${encode(key)}`,
  lectures: (courseId?: string, assignmentId?: string) =>
    courseId
      ? `${routePatterns.lectures}/${encode(courseId)}${assignmentId ? `/assignments/${encode(assignmentId)}` : ""}`
      : routePatterns.lectures,
  web: () => routePatterns.web,
  tools: () => routePatterns.tools,
  pastExams: (courseId?: string) =>
    courseId
      ? `${routePatterns.pastExams}/course/${encode(courseId)}`
      : routePatterns.pastExams,
  /** Course Info's reviews of one course. */
  courseReviews: (courseId: string) =>
    `${routePatterns.pastExams}/reviews/${encode(courseId)}`,
  settings: (section?: Section) =>
    section ? `${routePatterns.settings}/${section}` : routePatterns.settings,
  about: () => routePatterns.about,
  page: (page: Page) => paths[page](),
};

const definitions = Object.entries(routePatterns).map(([id, path]) => ({
  id,
  path,
}));
export function parseRoute(location: string) {
  const [pathname] = location.replace(/^#/, "").split("?");
  const match = matchRoutes(definitions, pathname)?.at(-1);
  const id = match?.route.id;
  const page: Page =
    id === "timetable"
      ? "timetable"
      : id === "course" ||
          id === "assignment" ||
          id === "lectures" ||
          id === "exam"
        ? "lectures"
        : id === "settings" || id === "section"
          ? "settings"
          : id === "web"
            ? "web"
            : id === "tools"
              ? "tools"
              : id === "pastExams" ||
                  id === "pastExamCourse" ||
                  id === "reviewCourse"
                ? "pastExams"
                : id === "about"
                  ? "about"
                  : "home";
  return {
    page,
    matched: Boolean(match),
    section: match?.params.section,
    courseId: match?.params.courseId,
    examCourseId: match?.params.examCourseId,
    reviewCourseId: match?.params.reviewCourseId,
    assignmentId: match?.params.aid,
    examKey: match?.params.examKey,
    examTerm: match?.params.examTerm,
  };
}

const sections = new Set<string>([
  "general",
  "accounts",
  "study",
  "notifications",
  "calendar",
  "appearance",
  "files",
  "backup",
  "cloud-backups",
  "sources",
  "automation",
  "developer",
  "agent",
  "extensions",
  "diagnostics",
  "identity",
  "my-reviews",
]);
export function isSection(value: string | undefined): value is Section {
  return value !== undefined && sections.has(value);
}
export function settingsSection(
  value: string | undefined,
  context: SectionContext,
): Section {
  if (
    isSection(value) &&
    sectionSupported(value, context) &&
    visibleSections(context).some((item) => item.id === sectionParent(value))
  )
    return value;
  return "general";
}

/** Runtime validation waits for courses/capabilities; redirects always replace history. */
export function routeRedirect(
  location: string,
  options: {
    context?: SectionContext;
    courses?: Pick<Course, "id" | "deletedAt">[];
  } = {},
) {
  const route = parseRoute(location);
  let target: string | undefined;
  if (!route.matched) target = paths.home();
  else if (route.page === "settings" && !isSection(route.section))
    target = paths.settings("general");
  else if (
    route.page === "settings" &&
    options.context &&
    settingsSection(route.section, options.context) !== route.section
  )
    target = paths.settings("general");
  else if (
    (route.courseId || route.examCourseId || route.reviewCourseId) &&
    options.courses &&
    !options.courses.some(
      (course) =>
        course.id ===
          (route.courseId ?? route.examCourseId ?? route.reviewCourseId) &&
        !course.deletedAt,
    )
  )
    target =
      route.examCourseId || route.reviewCourseId
        ? paths.pastExams()
        : paths.lectures();
  return target
    ? target + (location.includes("?") ? `?${location.split("?")[1]}` : "")
    : undefined;
}

/** Shared data route table. The layout owns Activities instead of rendering an Outlet. */
export function workspaceRoutes(Layout: ComponentType): RouteObject[] {
  const toHome: RouteObject["loader"] = ({ request }) =>
    replace(paths.home() + new URL(request.url).search);
  return [
    {
      path: "/",
      Component: Layout,
      children: [
        { index: true, loader: toHome },
        ...definitions.map(({ id, path }) => ({
          id,
          path,
          element: createElement(Fragment),
          ...(id === "settings"
            ? {
                loader: ({ request }: { request: Request }) =>
                  replace(
                    paths.settings("general") + new URL(request.url).search,
                  ),
              }
            : {}),
        })),
        { path: "*", loader: toHome },
      ],
    },
  ];
}
