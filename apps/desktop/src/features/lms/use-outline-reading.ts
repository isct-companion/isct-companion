import {
  loadReading,
  persistReading,
  type ReadingState,
  type OpenedContent,
} from "./reading-state";
import {
  useLayoutEffect,
  useCallback,
  useEffect,
  useEffectEvent,
  useMemo,
  useRef,
  useState,
} from "react";
import {
  useDebouncedCallback,
  useDidUpdate,
  useId,
  useMergedRef,
  useResizeObserver,
  useScrollIntoView,
  useScrollSpy,
  useWindowEvent,
} from "@mantine/hooks";
import type { Assignment } from "../../lib/model";
import { gravityTarget, sectionAt, useSpringScroll } from "./spring-scroll";
import type { Dispatch, SetStateAction } from "react";
import type { LessonContent } from "../../generated/persistence";

/**
 * A section as Core lays it out (`courseContent`), keyed by its LMS section
 * id (its number in a course without an LMS record) and named by its title.
 */
export type Section = Omit<LessonContent, "title"> & {
  id: number;
  title: string;
};

/** The rail's entry for course activities outside any section. */
export const ACTIVITIES = -1;

export function useOutlineReadingState(key: string) {
  const [saved] = useState(() => loadReading(key));
  const [expanded, setExpanded] = useState<string[]>(saved?.expanded ?? []);
  const [readingSection, setReadingSection] = useState(saved?.anchor?.id);
  const [query, setQuery] = useState("");
  const [focusLesson, setFocusLesson] = useState<number | undefined>(
    saved?.lesson,
  );
  const outline = useRef<HTMLDivElement>(null);
  return {
    saved,
    expanded,
    setExpanded,
    readingSection,
    setReadingSection,
    query,
    setQuery,
    focusLesson,
    setFocusLesson,
    outline,
  };
}

export function useOutlineReading(
  state: ReturnType<typeof useOutlineReadingState>,
  sections: Section[],
  lessons: Section[],
  at: Section | undefined,
  opened: OpenedContent | undefined,
) {
  const {
    saved,
    expanded,
    query,
    focusLesson,
    setFocusLesson,
    setReadingSection,
    outline,
  } = state;
  const current = useRef<ReadingState>({
    version: 3,
    expanded,
    opened,
    scroll: saved?.scroll ?? 0,
    anchor: saved?.anchor,
  });
  current.current = {
    ...current.current,
    expanded,
    opened,
    lesson: focusLesson,
  };
  // The whole course is laid out at once; lessons behave as pages of it.
  // Sections without a number (一般, 連絡先 …) sit in the flow and are
  // reached from the rail, like Activities outside any section.
  const pinned = useMemo(
    () => sections.filter((s) => !lessons.some((l) => l.id === s.id)),
    [sections, lessons],
  );
  const paged = lessons.length > 0 && !query.trim();
  // The page being read: set by arriving, the rail, a pull, or scrolling.
  const [page, setPage] = useState<number | undefined>(focusLesson);
  const shownId =
    page === ACTIVITIES || sections.some((s) => s.id === page) ? page : at?.id;
  const lessonId = lessons.some((l) => l.id === shownId) ? shownId : undefined;
  // Mantine's spy keeps the list of pages, looking them up again when the
  // content changes and when a kept page is shown. It searches the whole
  // document, where several course pages stay mounted, so its selector starts
  // at this outline's own id. Which page is read stays `sectionAt`'s: the spy
  // answers with the start nearest to its offset, which can be a lesson
  // further down than the one being read.
  const outlineId = useId();
  const { data: pages, reinitialize } = useScrollSpy({
    scrollHost: outline,
    selector: `#${outlineId} [data-page]`,
    getDepth: () => 1,
    getValue: (page) => page.dataset.page!,
  });
  const pageKeys = paged ? sections.map((s) => s.id).join() : "";
  useDidUpdate(reinitialize, [pageKeys]);
  const pageTops = () => pages.map((page) => page.getNode().offsetTop);

  // Sections attract like gravity wells. Scrolling itself stays native, with
  // its own speed and momentum, so a fast flick can fly over several
  // sections. Where it comes to rest decides: inside a section (the middle
  // of the outline) nothing pulls; with a section boundary near an edge of
  // the outline, the nearer section draws the outline to it, the new one by
  // bringing its start to the top, the old one by bringing its end back to
  // the bottom.
  const pull = useRef({
    /** Where a jump to a lesson is going; the page holds until it is there. */
    turning: null as number | null,
    placed: null as number | null,
  });
  const {
    moveTo,
    stop: stopScroll,
    arrive,
    moving,
  } = useSpringScroll(outline, () => (pull.current.turning = null));
  // Scrolling has come to rest once its events stop (momentum included).
  const settle = useDebouncedCallback(() => {
    const host = outline.current;
    const state = pull.current;
    if (!host || !paged || state.turning != null) return;
    if (state.placed != null && Math.abs(host.scrollTop - state.placed) < 1)
      return;
    state.placed = null;
    const target = gravityTarget(
      host.scrollTop,
      host.clientHeight,
      pageTops(),
      host.scrollHeight,
    );
    if (target) moveTo(pages[target.section].getNode(), target.alignment);
  }, 90);
  const goLesson = (id: number) => {
    const key = id === ACTIVITIES ? "activities" : String(id);
    const target = pages.find((page) => page.value === key)?.getNode();
    setPage(id);
    setFocusLesson(id);
    if (!outline.current || !target) return;
    // The page follows the scroll again once this scroll has arrived.
    pull.current.turning = target.offsetTop;
    // Only where the spring arrives counts as placed: a jump the person
    // interrupts rests where they stopped it, and gravity pulls as usual.
    pull.current.placed = moveTo(target, "start");
  };
  // Where the app itself puts the outline (arriving, revealing an assignment,
  // restoring the reading position) is where the person asked to be, so
  // gravity pulls only an outline the person scrolled. Every programmatic
  // placement of the outline goes through here.
  const placeOutline = useCallback(
    (apply: (host: HTMLDivElement) => void) => {
      const host = outline.current;
      if (!host) return;
      stopScroll();
      settle.cancel();
      apply(host);
      pull.current.placed = host.scrollTop;
    },
    [outline, stopScroll, settle],
  );
  // An assignment already in full view stays where it is, so asking for it
  // again never moves the outline.
  const revealAssignment = useCallback(
    (id: string) =>
      placeOutline((host) => {
        const card = host.querySelector<HTMLElement>(
          `[data-assignment="${CSS.escape(id)}"]`,
        );
        if (!card) return;
        const view = host.getBoundingClientRect();
        const box = card.getBoundingClientRect();
        if (box.height > 0 && box.top >= view.top && box.bottom <= view.bottom)
          return;
        card.scrollIntoView?.({
          block: box.height > view.height ? "start" : "center",
        });
      }),
    [placeOutline],
  );
  const pageRef = useRef(shownId);
  pageRef.current = shownId;
  // Scrolling keeps the page in step with what is read.
  const followScroll = (host: HTMLDivElement) => {
    // An event from before the page was hidden, where nothing has a place.
    if (!host.clientHeight) return;
    // The app's own spring scrolls do not count as coming to rest.
    if (!moving()) settle();
    const state = pull.current;
    if (state.turning != null) {
      if (Math.abs(host.scrollTop - state.turning) > 2) return;
      state.turning = null;
    }
    if (!paged) return;
    const index = sectionAt(host.scrollTop, host.clientHeight, pageTops());
    if (index == null) return;
    const key = pages[index].value;
    const found = key === "activities" ? ACTIVITIES : Number(key);
    if (found !== pageRef.current) setPage(found);
  };
  // Keep the current lesson visible on a rail that scrolls.
  const {
    scrollableRef: rail,
    targetRef: currentStop,
    scrollIntoView: showStop,
  } = useScrollIntoView<HTMLElement, HTMLDivElement>({ duration: 250 });
  const [railSize, { height: railHeight }] =
    useResizeObserver<HTMLDivElement>();
  const railRef = useMergedRef(rail, railSize);
  useLayoutEffect(() => {
    const nav = rail.current;
    const current = nav?.querySelector<HTMLElement>('[aria-current="step"]');
    if (!nav || !current) return;
    if (
      current.offsetTop >= nav.scrollTop &&
      current.offsetTop + current.offsetHeight <=
        nav.scrollTop + nav.clientHeight
    )
      return;
    currentStop.current = current;
    showStop({ alignment: "center" });
  }, [
    shownId,
    paged,
    lessons,
    pinned.length,
    railHeight,
    rail,
    currentStop,
    showStop,
  ]);
  const recordPosition = useCallback(
    (host: HTMLDivElement) => {
      const viewport = host.getBoundingClientRect();
      if (viewport.height <= 0) return;
      current.current.scroll = host.scrollTop;
      if (query) return;
      const center = viewport.top + viewport.height / 2;
      let closest:
        { el: HTMLElement; rect: DOMRect; distance: number } | undefined;
      // Scan once without allocating and sorting a second array on every scroll.
      for (const el of host.querySelectorAll<HTMLElement>(
        "[data-reading-section]",
      )) {
        const rect = el.getBoundingClientRect();
        if (rect.height <= 0) continue;
        const distance =
          center < rect.top
            ? rect.top - center
            : center > rect.bottom
              ? center - rect.bottom
              : 0;
        if (!closest || distance < closest.distance)
          closest = { el, rect, distance };
        if (distance === 0) break;
      }
      if (!closest || !closest.rect.height) return;
      const id = closest.el.dataset.readingSection!;
      current.current.anchor = {
        id,
        ratio: Math.max(
          0,
          Math.min(1, (center - closest.rect.top) / closest.rect.height),
        ),
      };
      setReadingSection(id);
    },
    [query, setReadingSection],
  );
  // A page hidden during a jump is there when it returns. In a layout effect:
  // by the time an ordinary one is cleaned up, it has lost its layout.
  const leave = useEffectEvent(() => {
    if (!outline.current || !moving()) return;
    arrive();
    recordPosition(outline.current);
  });
  useLayoutEffect(() => () => leave(), []);

  return {
    pinned,
    paged,
    shownId,
    lessonId,
    outlineId,
    railRef,
    goLesson,
    revealAssignment,
    recordPosition,
    followScroll,
    stopScroll,
    current,
    setPage,
    placeOutline,
  };
}

export function useOutlineEntrance({
  key,
  deviceId,
  state,
  reading,
  contentRead,
  entry,
  assignments,
  sections,
  lessons,
  at,
  opened,
  setOpenDetails,
  setViewing,
}: {
  key: string;
  deviceId: string;
  state: ReturnType<typeof useOutlineReadingState>;
  reading: ReturnType<typeof useOutlineReading>;
  contentRead: boolean;
  entry: { request: number; assignmentId?: string };
  assignments: Assignment[];
  sections: Section[];
  lessons: Section[];
  at: Section | undefined;
  opened: OpenedContent | undefined;
  setOpenDetails: Dispatch<SetStateAction<string[]>>;
  setViewing: Dispatch<SetStateAction<boolean>>;
}) {
  const { outline, setExpanded, setFocusLesson } = state;
  const { current, setPage, placeOutline, revealAssignment } = reading;
  const positionedRequest = useRef<number | undefined>(undefined);
  useEffect(() => {
    // Revealing Activity resumes the retained DOM; only a new entrance repositions it.
    if (positionedRequest.current === entry.request || !contentRead) return;
    const assignment = assignments.find((a) => a.id === entry.assignmentId);
    if (assignment) {
      const section = sections.find((s) =>
        s.assignmentIds.includes(assignment.id),
      );
      if (section) {
        const key = `section:${section.id}`;
        setExpanded((previous) =>
          previous.includes(key)
            ? previous.filter((id) => id !== key)
            : previous,
        );
        if (lessons.some((l) => l.id === section.id)) {
          setFocusLesson(section.id);
          setPage(section.id);
        }
      }
      // Arriving at one assignment shows its requirements at once.
      setOpenDetails((list) =>
        list.includes(assignment.id) ? list : [...list, assignment.id],
      );
      setViewing(false);
    }
    // No date→section association exists in the current importer. Resume the
    // real reading position rather than guessing the lesson from the week.
    const frame = requestAnimationFrame(() => {
      positionedRequest.current = entry.request;
      if (assignment) return revealAssignment(assignment.id);
      placeOutline((host) => {
        const anchor = current.current.anchor;
        const element =
          anchor &&
          [
            ...host.querySelectorAll<HTMLElement>("[data-reading-section]"),
          ].find((el) => el.dataset.readingSection === anchor.id);
        if (element && anchor) {
          const panel = host.getBoundingClientRect();
          const rect = element.getBoundingClientRect();
          host.scrollTop +=
            rect.top -
            panel.top +
            rect.height * anchor.ratio -
            panel.height / 2;
        } else if (lessons.length && at) {
          // Arriving at a lesson course opens the page the course is at.
          const page = host.querySelector<HTMLElement>(
            `[data-page="${at.id}"]`,
          );
          host.scrollTop = page?.offsetTop ?? 0;
          setPage(at.id);
        } else host.scrollTop = current.current.scroll;
      });
    });
    return () => cancelAnimationFrame(frame);
    // Explicit entrance only; refreshing content must never jump the reader.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [entry.request, contentRead]);
  const saveReading = () => persistReading(key, deviceId, current.current);
  useWindowEvent("pagehide", saveReading);
  // eslint-disable-next-line react-hooks/exhaustive-deps
  useEffect(() => saveReading, [key]);
  const beside = Boolean(opened);
  useLayoutEffect(() => {
    const host = outline.current;
    const anchor = current.current.anchor;
    if (!host || !anchor) return;
    const element = [
      ...host.querySelectorAll<HTMLElement>("[data-reading-section]"),
    ].find((el) => el.dataset.readingSection === anchor.id);
    if (!element) return;
    const panel = host.getBoundingClientRect();
    const rect = element.getBoundingClientRect();
    if (panel.height > 0 && rect.height > 0)
      placeOutline(() => {
        host.scrollTop +=
          rect.top - panel.top + rect.height * anchor.ratio - panel.height / 2;
      });
    // `beside` narrows the outline: the same spot is put back in view.
  }, [beside, current, outline, placeOutline]);
}
