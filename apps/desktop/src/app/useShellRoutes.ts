import { useEffect, useMemo, useRef, useState } from "react";
import { useBlocker, useLocation, useMatch, useParams } from "react-router";
import { clearZoom } from "../components/timetable/course-zoom";
import { notify } from "../components/notifications/notify";
import type { CourseEntry } from "../features/lms";
import type { Course, TermId } from "../lib/model";
import type { Page, Section } from "../lib/route-contract";
import { desktopBridge } from "../platform/native";
import { hideNativeSchoolWeb } from "../platform/school-web-exit";
import type { useAnimatedNavigate } from "./navigation";
import { parseRoute, paths, routePatterns, routeRedirect } from "./routes";

/** The page the address names, what each page that stays mounted was last
 * opened on, and leaving a page that shows a school site. `courses` is
 * undefined until the workspace is in. */
export function useShellRoutes(
  navigate: ReturnType<typeof useAnimatedNavigate>,
  courses: Course[] | undefined,
) {
  const location = useLocation();
  const params = useParams();
  const timetableMatch = useMatch(routePatterns.timetable);
  const lecturesMatch = useMatch(`${routePatterns.lectures}/*`);
  const webMatch = useMatch(`${routePatterns.web}/*`);
  const toolsMatch = useMatch(routePatterns.tools);
  const pastExamsMatch = useMatch(`${routePatterns.pastExams}/*`);
  const settingsMatch = useMatch(`${routePatterns.settings}/*`);
  const aboutMatch = useMatch(routePatterns.about);
  const page: Page = timetableMatch
    ? "timetable"
    : lecturesMatch
      ? "lectures"
      : webMatch
        ? "web"
        : toolsMatch
          ? "tools"
          : pastExamsMatch
            ? "pastExams"
            : settingsMatch
              ? "settings"
              : aboutMatch
                ? "about"
                : "home";
  const section = (params.section ?? "general") as Section;
  const [mountedPages, setMountedPages] = useState<Page[]>([page]);
  if (!mountedPages.includes(page)) setMountedPages([...mountedPages, page]);
  const pageRef = useRef<Page>(page);
  pageRef.current = page;
  // Switching pages returns to where each page was left (open lecture,
  // settings section); the course drawer query is not carried.
  const pageLocations = useRef<Partial<Record<Page, string>>>({});
  pageLocations.current[page] = location.pathname;
  // A course zoom stays paired while the course is shown, so back reverses
  // it; once a page other than the course has played its transition, it ends.
  useEffect(() => {
    if (page === "lectures") return;
    const timer = setTimeout(clearZoom, 400);
    return () => clearTimeout(timer);
  }, [page]);
  const pagePath = (next: Page) =>
    pageLocations.current[next] ?? paths.page(next);
  // Hidden Activities keep their last route props so another page's params
  // cannot replace retained subpages. Visible navigation always reads the URL.
  const renderedRoutes = useRef({
    section,
    lectureEntry: null as CourseEntry | null,
    examEntry: null as { key: string; term: TermId; request: number } | null,
    pastExamCourse: null as { courseId: string; key: string } | null,
  });
  // Timing context and repeated entrances stay in history state, outside the URL.
  // Returning through the page's remembered URL carries no state; it resumes
  // the retained entrance rather than starting a new one.
  const lectureEntry = useMemo<CourseEntry | null>(() => {
    if (!params.courseId) return null;
    const retained = renderedRoutes.current.lectureEntry;
    return {
      ...location.state?.lectureContext,
      courseId: params.courseId,
      assignmentId: params.aid,
      request:
        location.state?.lectureRequest ??
        (retained?.courseId === params.courseId &&
        retained.assignmentId === params.aid
          ? retained.request
          : Date.now()),
    };
  }, [params.courseId, params.aid, location.state?.lectureRequest]);
  const examEntry = useMemo(() => {
    if (!params.examKey || !params.examTerm) return null;
    const retained = renderedRoutes.current.examEntry;
    return {
      key: params.examKey,
      term: params.examTerm as TermId,
      request:
        location.state?.lectureRequest ??
        (retained?.key === params.examKey && retained.term === params.examTerm
          ? retained.request
          : Date.now()),
    };
  }, [params.examKey, params.examTerm, location.state?.lectureRequest]);
  if (page === "settings") renderedRoutes.current.section = section;
  if (page === "lectures") {
    renderedRoutes.current.lectureEntry = lectureEntry;
    renderedRoutes.current.examEntry = examEntry;
  }
  if (page === "pastExams") {
    const courseId = params.examCourseId;
    const retained = renderedRoutes.current.pastExamCourse;
    renderedRoutes.current.pastExamCourse = courseId
      ? {
          courseId,
          key:
            retained?.courseId === courseId &&
            !location.state?.pastExamsShortcut
              ? retained.key
              : location.key,
        }
      : null;
  }
  const blocker = useBlocker(
    ({ nextLocation }) =>
      (page === "web" || (page === "lectures" && Boolean(params.courseId))) &&
      parseRoute(nextLocation.pathname).page !== page,
  );
  useEffect(() => {
    if (blocker.state !== "blocked") return;
    let cancelled = false;
    void hideNativeSchoolWeb()
      .then(() => {
        if (cancelled) return;
        if (page === "web") {
          void desktopBridge?.setKyomuGuide?.([]).catch(() => undefined);
        }
        blocker.proceed();
      })
      .catch((error) => {
        if (cancelled) return;
        notify.error(error);
        blocker.reset();
      });
    return () => {
      cancelled = true;
    };
  }, [blocker, page]);
  useEffect(() => {
    if (!courses) return;
    const target = routeRedirect(location.pathname + location.search, {
      courses,
    });
    if (target) void navigate(target, { replace: true });
  }, [location.pathname, location.search, courses, navigate]);
  useEffect(() => {
    if (pageRef.current !== "web" && !params.courseId)
      void hideNativeSchoolWeb().catch(notify.error);
  }, []);
  return {
    page,
    location,
    mountedPages,
    /** The course the address names; null on the list of courses. */
    lectureEntry,
    /** What each kept page shows, visible or not. */
    kept: renderedRoutes.current,
    pagePath,
  };
}
