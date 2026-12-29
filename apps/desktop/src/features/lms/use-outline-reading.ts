import {
  useLayoutEffect,
  useCallback,
  useEffect,
  useEffectEvent,
  useMemo,
  useRef,
  useState,
} from 'react'
import {
  useDebouncedCallback,
  useDidUpdate,
  useId,
  useScrollSpy,
  useWindowEvent,
} from '@mantine/hooks'
import type { CourseEntry } from './course-entry'
import {
  loadReading,
  persistReading,
  type OpenedContent,
  type ReadingState,
} from './reading-state'
import { gravityTarget, sectionAt, useSpringScroll } from './spring-scroll'
import type { CourseView } from './use-course-view'

/** The rail's entry for course activities outside any section. */
export const ACTIVITIES = -1

const readingSections = (host: HTMLElement) =>
  host.querySelectorAll<HTMLElement>('[data-reading-section]')

/** Scrolls so that `ratio` of the way down `section` is the outline's middle. */
const centreOn = (host: HTMLElement, section: HTMLElement, ratio: number) => {
  const panel = host.getBoundingClientRect()
  const rect = section.getBoundingClientRect()
  host.scrollTop += rect.top - panel.top + rect.height * ratio - panel.height / 2
}

const anchoredSection = (host: HTMLElement, anchor: ReadingState['anchor']) =>
  [...readingSections(host)].find((el) => el.dataset.readingSection === anchor?.id)

export type OutlineState = ReturnType<typeof useOutlineState>
export type OutlineReading = ReturnType<typeof useOutlineReading>

/** What is open, folded and searched in a course's outline. It starts as the
 * course was last left. */
export function useOutlineState(key: string) {
  const [saved] = useState(() => loadReading(key))
  // Kept as `expanded` in what is saved, from when it named the open ones.
  const [folded, setFolded] = useState<string[]>(saved?.expanded ?? [])
  const [readingSection, setReadingSection] = useState(saved?.anchor?.id)
  const [query, setQuery] = useState('')
  const [focusLesson, setFocusLesson] = useState<number | undefined>(saved?.lesson)
  const [openDetails, setOpenDetails] = useState<string[]>([])
  const [opened, setOpened] = useState<OpenedContent | undefined>(saved?.opened)
  // Outline and viewer take turns when the workspace pane is narrow. A saved
  // reader restored into a narrow pane starts on the viewer, not hidden.
  const [viewing, setViewing] = useState(Boolean(saved?.opened))
  const outline = useRef<HTMLDivElement>(null)
  return {
    saved,
    folded,
    setFolded,
    readingSection,
    setReadingSection,
    query,
    setQuery,
    focusLesson,
    setFocusLesson,
    openDetails,
    setOpenDetails,
    opened,
    setOpened,
    viewing,
    setViewing,
    outline,
  }
}

/** Where in the outline the person reads, and how it moves: by hand, by the
 * rail, and by the pull of its sections. */
export function useOutlineReading(state: OutlineState, view: CourseView) {
  const { saved, folded, query, focusLesson, opened, outline } = state
  const { setFocusLesson, setReadingSection } = state
  const { sections, lessons, at } = view
  const current = useRef<ReadingState>({
    version: 3,
    expanded: folded,
    opened,
    scroll: saved?.scroll ?? 0,
    anchor: saved?.anchor,
  })
  current.current = {
    ...current.current,
    expanded: folded,
    opened,
    lesson: focusLesson,
  }
  // The whole course is laid out at once; lessons behave as pages of it.
  // Sections without a number (一般, 連絡先 …) sit in the flow and are
  // reached from the rail, like Activities outside any section.
  const pinned = useMemo(
    () => sections.filter((section) => section.number == null),
    [sections]
  )
  const paged = lessons.length > 0 && !query.trim()
  // The page being read: set by arriving, the rail, a pull, or scrolling.
  const [page, setPage] = useState<number | undefined>(focusLesson)
  const shownId =
    page === ACTIVITIES || sections.some((s) => s.id === page) ? page : at?.id
  const lessonId = lessons.some((l) => l.id === shownId) ? shownId : undefined
  // Mantine's spy keeps the list of pages, looking them up again when the
  // content changes and when a kept page is shown. It searches the whole
  // document, where several course pages stay mounted, so its selector starts
  // at this outline's own id. Which page is read stays `sectionAt`'s: the spy
  // answers with the start nearest to its offset, which can be a lesson
  // further down than the one being read.
  const outlineId = useId()
  const { data: pages, reinitialize } = useScrollSpy({
    scrollHost: outline,
    selector: `#${outlineId} [data-page]`,
    getDepth: () => 1,
    getValue: (page) => page.dataset.page ?? '',
  })
  const pageKeys = paged ? sections.map((s) => s.id).join() : ''
  useDidUpdate(reinitialize, [pageKeys])
  const pageTops = () => pages.map((page) => page.getNode().offsetTop)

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
  })
  const {
    moveTo,
    stop: stopScroll,
    arrive,
    moving,
  } = useSpringScroll(outline, () => (pull.current.turning = null))
  // Scrolling has come to rest once its events stop (momentum included).
  const settle = useDebouncedCallback(() => {
    const host = outline.current
    const state = pull.current
    if (!host || !paged || state.turning != null) return
    if (state.placed != null && Math.abs(host.scrollTop - state.placed) < 1) return
    state.placed = null
    const target = gravityTarget(
      host.scrollTop,
      host.clientHeight,
      pageTops(),
      host.scrollHeight
    )
    if (target) moveTo(pages[target.section].getNode(), target.alignment)
  }, 90)
  const goLesson = (id: number) => {
    const key = id === ACTIVITIES ? 'activities' : String(id)
    const target = pages.find((page) => page.value === key)?.getNode()
    setPage(id)
    setFocusLesson(id)
    if (!outline.current || !target) return
    // The page follows the scroll again once this scroll has arrived.
    pull.current.turning = target.offsetTop
    // Only where the spring arrives counts as placed: a jump the person
    // interrupts rests where they stopped it, and gravity pulls as usual.
    pull.current.placed = moveTo(target, 'start')
  }
  // Where the app itself puts the outline (arriving, revealing an assignment,
  // restoring the reading position) is where the person asked to be, so
  // gravity pulls only an outline the person scrolled. Every programmatic
  // placement of the outline goes through here.
  const placeOutline = useCallback(
    (apply: (host: HTMLDivElement) => void) => {
      const host = outline.current
      if (!host) return
      stopScroll()
      settle.cancel()
      apply(host)
      pull.current.placed = host.scrollTop
    },
    [outline, stopScroll, settle]
  )
  // An assignment already in full view stays where it is, so asking for it
  // again never moves the outline.
  const revealAssignment = useCallback(
    (id: string) =>
      placeOutline((host) => {
        const card = host.querySelector<HTMLElement>(
          `[data-assignment="${CSS.escape(id)}"]`
        )
        if (!card) return
        const view = host.getBoundingClientRect()
        const box = card.getBoundingClientRect()
        if (box.height > 0 && box.top >= view.top && box.bottom <= view.bottom) return
        card.scrollIntoView?.({
          block: box.height > view.height ? 'start' : 'center',
        })
      }),
    [placeOutline]
  )
  const pageRef = useRef(shownId)
  pageRef.current = shownId
  // Scrolling keeps the page in step with what is read.
  const followScroll = (host: HTMLDivElement) => {
    // An event from before the page was hidden, where nothing has a place.
    if (!host.clientHeight) return
    // The app's own spring scrolls do not count as coming to rest.
    if (!moving()) settle()
    const state = pull.current
    if (state.turning != null) {
      if (Math.abs(host.scrollTop - state.turning) > 2) return
      state.turning = null
    }
    if (!paged) return
    const index = sectionAt(host.scrollTop, host.clientHeight, pageTops())
    if (index == null) return
    const key = pages[index].value
    const found = key === 'activities' ? ACTIVITIES : Number(key)
    if (found !== pageRef.current) setPage(found)
  }
  const recordPosition = useCallback(
    (host: HTMLDivElement) => {
      const viewport = host.getBoundingClientRect()
      if (viewport.height <= 0) return
      current.current.scroll = host.scrollTop
      if (query) return
      const center = viewport.top + viewport.height / 2
      let closest: { el: HTMLElement; rect: DOMRect; distance: number } | undefined
      // Scan once without allocating and sorting a second array on every scroll.
      for (const el of readingSections(host)) {
        const rect = el.getBoundingClientRect()
        if (rect.height <= 0) continue
        const distance = Math.max(rect.top - center, center - rect.bottom, 0)
        if (!closest || distance < closest.distance) closest = { el, rect, distance }
        if (distance === 0) break
      }
      const id = closest?.el.dataset.readingSection
      if (!closest || !id) return
      current.current.anchor = {
        id,
        ratio: Math.max(
          0,
          Math.min(1, (center - closest.rect.top) / closest.rect.height)
        ),
      }
      setReadingSection(id)
    },
    [query, setReadingSection]
  )
  // A page hidden during a jump is there when it returns. In a layout effect:
  // by the time an ordinary one is cleaned up, it has lost its layout.
  const leave = useEffectEvent(() => {
    if (!outline.current || !moving()) return
    arrive()
    recordPosition(outline.current)
  })
  useLayoutEffect(() => () => leave(), [])

  return {
    pinned,
    paged,
    shownId,
    lessonId,
    outlineId,
    goLesson,
    revealAssignment,
    recordPosition,
    followScroll,
    stopScroll,
    current,
    setPage,
    placeOutline,
  }
}

interface OutlineEntranceOptions {
  key: string
  deviceId: string
  entry: CourseEntry
  state: OutlineState
  reading: OutlineReading
  view: CourseView
}

/** Puts the outline where the person arrives, and keeps where they left. */
export function useOutlineEntrance({
  key,
  deviceId,
  entry,
  state,
  reading,
  view,
}: OutlineEntranceOptions) {
  const { outline, setFolded, setFocusLesson, setOpenDetails, setViewing } = state
  const { current, setPage, placeOutline, revealAssignment } = reading
  const { contentRead, assignments, sections, lessons, at } = view
  const positionedRequest = useRef<number | undefined>(undefined)
  useEffect(() => {
    // Revealing Activity resumes the retained DOM; only a new entrance repositions it.
    if (positionedRequest.current === entry.request || !contentRead) return
    const assignment = assignments.find((a) => a.id === entry.assignmentId)
    if (assignment) {
      const section = sections.find((s) => s.assignmentIds.includes(assignment.id))
      if (section) {
        const folding = `section:${section.id}`
        setFolded((list) => list.filter((id) => id !== folding))
        if (lessons.some((l) => l.id === section.id)) {
          setFocusLesson(section.id)
          setPage(section.id)
        }
      }
      // Arriving at one assignment shows its requirements at once.
      setOpenDetails((list) =>
        list.includes(assignment.id) ? list : [...list, assignment.id]
      )
      setViewing(false)
    }
    // No date→section association exists in the current importer. Resume the
    // real reading position rather than guessing the lesson from the week.
    const frame = requestAnimationFrame(() => {
      positionedRequest.current = entry.request
      if (assignment) return revealAssignment(assignment.id)
      placeOutline((host) => {
        const { anchor, scroll } = current.current
        const section = anchoredSection(host, anchor)
        if (section && anchor) {
          centreOn(host, section, anchor.ratio)
        } else if (lessons.length && at) {
          // Arriving at a lesson course opens the page the course is at.
          const page = host.querySelector<HTMLElement>(`[data-page="${at.id}"]`)
          host.scrollTop = page?.offsetTop ?? 0
          setPage(at.id)
        } else host.scrollTop = scroll
      })
    })
    return () => cancelAnimationFrame(frame)
    // Explicit entrance only; refreshing content must never jump the reader.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [entry.request, contentRead])
  const saveReading = () => persistReading(key, deviceId, current.current)
  useWindowEvent('pagehide', saveReading)
  // eslint-disable-next-line react-hooks/exhaustive-deps
  useEffect(() => saveReading, [key])
  const beside = Boolean(state.opened)
  useLayoutEffect(() => {
    const host = outline.current
    const anchor = current.current.anchor
    if (!host || !anchor) return
    const section = anchoredSection(host, anchor)
    if (!section || !host.clientHeight || !section.offsetHeight) return
    placeOutline(() => centreOn(host, section, anchor.ratio))
    // `beside` narrows the outline: the same spot is put back in view.
  }, [beside, current, outline, placeOutline])
}
