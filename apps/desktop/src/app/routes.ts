import { createElement, Fragment, type ComponentType } from "react";
import { matchRoutes, replace, type RouteObject } from "react-router";
import type { Course } from "@app/lib/model";
import type { Page } from "@app/lib/route-contract";
import { paths, routePatterns } from "@app/lib/paths";
import {
  isSection,
  settingsSection,
  type SectionContext,
} from "@app/pages/settings/registry";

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
      : id === "course" || id === "assignment" || id === "lectures"
        ? "lectures"
        : id === "settings" || id === "section"
          ? "settings"
          : id === "web"
            ? "web"
            : id === "tools"
              ? "tools"
              : id === "pastExams" || id === "pastExamCourse" || id === "exam"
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
    assignmentId: match?.params.aid,
    examKey: match?.params.examKey,
    examTerm: match?.params.examTerm,
  };
}

/** Runtime validation waits for courses/capabilities; redirects always replace history. */
export function routeRedirect(
  location: string,
  options: {
    context?: SectionContext;
    courses?: Pick<Course, "id">[];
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
    (route.courseId || route.examCourseId) &&
    options.courses &&
    !options.courses.some(
      (course) => course.id === (route.courseId ?? route.examCourseId),
    )
  )
    target = route.examCourseId ? paths.pastExams() : paths.lectures();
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
