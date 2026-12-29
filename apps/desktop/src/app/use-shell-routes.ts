import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useBlocker, useLocation, useMatch, useParams } from "react-router";
import { clearZoom, zoomArmed } from "@app/features/timetable/course-zoom";
import { notify } from "@app/stores/notifications";
import type { CourseEntry } from "@app/features/lms";
import type { Course, TermId } from "@app/lib/model";
import type { Page, Section } from "@app/lib/route-contract";
import { desktopBridge } from "@app/api/desktop-bridge";
import { hideNativeSchoolWeb } from "@app/platform/school-web-exit";
import type { usePageNavigate } from "@app/features/navigation";
import { paths, routePatterns } from "@app/lib/paths";
import { parseRoute, routeRedirect } from "./routes";

/** The page the address names, what each page that stays mounted was last
 * opened on, and leaving a page that shows a school site. `courses` is
 * undefined until the workspace is in. */
export function useShellRoutes(
  navigate: ReturnType<typeof usePageNavigate>,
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
  // Whether the shown page entered is settled as it takes over, so ending a
  // zoom later does not start its entrance; the first page just appears.
  const [shown, setShown] = useState({ page, mounted: [page], enters: false });
  if (shown.page !== page)
    setShown({
      page,
      mounted: [...new Set([...shown.mounted, page])],
      enters: !zoomArmed(),
    });
  const pageRef = useRef<Page>(page);
  pageRef.current = page;
  // Switching pages returns to where each page was left (open lecture,
  // settings section); the course drawer query is not carried.
  const pageLocations = useRef<Partial<Record<Page, string>>>({});
  pageLocations.current[page] = location.pathname;
  // A course zoom stays paired while the course is shown, so back reverses
  // it; once that has played, the zoom ends.
  useEffect(() => {
    if (page === "lectures") return;
    const timer = setTimeout(clearZoom, 400);
    return () => clearTimeout(timer);
  }, [page]);
  const pagePath = useCallback(
    (next: Page) => pageLocations.current[next] ?? paths.page(next),
    [],
  );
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
    // The context comes with its request; a new object for the same request
    // (Back, Forward) is not a new entrance.
    // eslint-disable-next-line react-hooks/exhaustive-deps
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
  if (page === "lectures") renderedRoutes.current.lectureEntry = lectureEntry;
  if (page === "pastExams") {
    renderedRoutes.current.examEntry = examEntry;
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
          void desktopBridge.setKyomuGuide([]).catch(() => undefined);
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
    // Once, for a view left over from before this page loaded.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  return {
    page,
    location,
    mountedPages: shown.mounted,
    /** The shown page plays its entrance; a course zoom replaces it. */
    pageEnters: shown.enters,
    /** The course the address names; null on the list of courses. */
    lectureEntry,
    /** What each kept page shows, visible or not. */
    kept: renderedRoutes.current,
    pagePath,
  };
}
