// @vitest-environment jsdom
import { act } from 'react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import {
  buttonByText,
  segmentByText,
  click,
  chooseOption,
  courseFor,
  mountApp,
  offering,
  overviewFor,
  planItemFor,
  planningWeekFor,
  required,
  lectureListFor,
  textOf,
  typeInto,
  until,
  workspaceFixture,
  type FakeCore,
  type FakeCoreOptions,
  type MountedApp,
  FINDER_READS,
  emit,
  syncSnapshot,
  sent,
  press,
  find,
  findButton,
  deferred,
} from '@tests/harness'
import { paths } from '@app/lib/paths'
import type {
  Condition,
  CourseCheck,
  Factor,
  FinderAction,
  FinderCourse,
  FinderPage,
  FinderRowView,
  CourseSyllabus,
  SyllabusView,
} from '@app/generated/persistence'
import type { Course, TermId } from '@app/lib/model'

/**
 * The course planner over the real shell and a scripted Core.
 *
 * The legacy suites mounted `Courses`, `CourseFinder`, `CourseEditor` and
 * `YearQuarterPicker` directly and replaced `core-query` / `finder-query` with
 * `vi.mock`. Here every page is reached through the shipped routes, and the
 * harness answers the real query path with `queries` / `finderHandler`, so a
 * passing test says something about the app rather than about a mock.
 *
 * Local helpers below exist because the harness has no finder-page builder.
 */

const FALLBACK = '2026-3Q' as TermId

/* ------------------------------------------------------------------ *
 * A scripted finder_query page, the way Core would build one.
 * ------------------------------------------------------------------ */

type FinderOptions = {
  courses: FinderCourse[]
  /** Rows the finder only returns once unavailable courses are asked for. */
  widened?: FinderCourse[]
  eligibility?: Record<string, { status: string; reason: string }>
  recommended?: Record<string, { group: string; mark?: string }>
  suggestions?: FinderPage['suggestions']
}

function factorFor(key: string): Factor {
  const condition: Condition = {
    type: 'time',
    key,
    label: key,
    values: [],
  }
  return { type: 'time', alts: [condition] }
}

/** Mirrors the one thing Core decides for an action: the keys that follow. */
function keysAfterAction(keys: string[], action: FinderAction | null | undefined) {
  if (action?.kind === 'commit') return [...new Set([...keys, action.key])]
  if (action?.kind !== 'toggleTime') return keys
  return action.append ? [...new Set([...keys, action.key])] : [action.key]
}

function finderPage(
  options: FinderOptions,
  request: Record<string, unknown>,
  core: FakeCore
): FinderPage {
  const keys = (request.keys as string[] | undefined) ?? []
  const includeIneligible = Boolean(request.includeIneligible)
  const action = request.action as FinderAction | null | undefined
  const nextKeys = keysAfterAction(keys, action)
  const courses = [
    ...options.courses,
    ...(includeIneligible ? (options.widened ?? []) : []),
  ]
  const eligibility = options.eligibility ?? {}
  const placedOfferingIds = core.workspace.courses
    .map((row) => row.offeringId)
    .filter((id): id is string => !!id)
  const row = (course: FinderCourse): FinderRowView => {
    const verdict = eligibility[course.id]
    return {
      course,
      matched: [],
      placed: placedOfferingIds.includes(course.id),
      clashes: [],
      credits: course.credits.lecture + course.credits.exercise + course.credits.lab,
      ...(verdict && verdict.status !== 'allowed'
        ? { eligibility: verdict as FinderRowView['eligibility'] }
        : {}),
      ...(options.recommended?.[course.code]
        ? { recommended: options.recommended[course.code] }
        : {}),
    }
  }
  const offset = Number(request.offset ?? 0)
  const limit = Number(request.limit ?? 100)
  return {
    context: {
      recommended: options.recommended ?? {},
      departments: [],
    },
    factors: nextKeys.map(factorFor),
    duplicates: 0,
    keys: nextKeys,
    live: String(request.input ?? ''),
    suggestions: options.suggestions ?? [],
    total: courses.length,
    offset,
    rows: courses.slice(offset, offset + limit).map(row),
    stored: options.courses.length + (options.widened?.length ?? 0),
    ineligible: Object.values(eligibility).filter(
      (verdict) => verdict.status === 'ineligible'
    ).length,
    // Core highlights the slots of the time conditions.
    activeSlots: nextKeys.flatMap((key) => {
      const time = /^([月火水木金土])(\d+)-(\d+)$/.exec(key)
      return time ? [`${'月火水木金土'.indexOf(time[1]) + 1}:${time[2]}-${time[3]}`] : []
    }),
    placedOfferingIds,
    commitKey: null,
    pasteHandled: false,
    pasted: [],
    missingCodes: [],
    otherQuarterCodes: [],
    ineligibleCodes: [],
    catalogVersion: 1,
    contentRevision: `${core.seq}`,
    reads: FINDER_READS,
    seq: 0,
  }
}

type Handle = (command: string, args: Record<string, unknown>, core: FakeCore) => unknown

/** A `handle` answering `finder_query` from `options`, and `extra` the rest. */
const finderHandler =
  (options: FinderOptions, extra?: Handle): Handle =>
  (command, args, core) => {
    if (command === 'finder_query')
      return finderPage(options, args.request as Record<string, unknown>, core)
    return extra?.(command, args, core)
  }

/* ------------------------------------------------------------------ *
 * Shell helpers.
 * ------------------------------------------------------------------ */

const settled = <T,>(check: () => T) => until(check, { timeout: 15_000 })

function timetableTitles(host: HTMLElement): string[] {
  return [
    ...new Set(
      [...host.querySelectorAll('.ttBlock b')].map((node) => node.textContent ?? '')
    ),
  ]
}

/** The workstation timetable opens as the planner; waits for its search panel. */
async function enablePlanning(app: MountedApp, focus = true): Promise<HTMLInputElement> {
  const input = await find<HTMLInputElement>(app.host, '#course-finder-input')
  if (focus) await act(async () => input.focus())
  return input
}

async function clickSlot(app: MountedApp, column: number, append: boolean) {
  const slots = app.host
    .querySelectorAll('.ttCol')
    [column].querySelectorAll<HTMLButtonElement>('.ttSlot')
  const slot = slots[0]
  if (!slot) throw new Error(`column ${column} has no pickable slot`)
  await act(async () => {
    slot.dispatchEvent(new MouseEvent('click', { bubbles: true, metaKey: append }))
  })
}

function pills(host: HTMLElement): string[] {
  return textOf(host, '[data-condition]').map((text) => text.replace(/×$/, ''))
}

/* ------------------------------------------------------------------ *
 * Fixtures.
 * ------------------------------------------------------------------ */

const TERMS: TermId[] = [
  '2025-1Q',
  '2025-2Q',
  '2025-3Q',
  '2025-4Q',
  '2026-1Q',
  '2026-2Q',
  '2026-3Q',
  '2026-4Q',
]

const eligible = offering('202602421', 'CSC.T252', 'Graph Algorithms')
const eligibleCourse = courseFor(eligible)
const clashing = offering('202600009', 'CSC.T999', 'Clashing Lecture')
const clashingCourse = courseFor(clashing)
/** Only returned once unavailable courses are asked for. */
const hidden = offering('202609999', 'CSC.X000', 'Only When Shown')

let app: MountedApp | undefined

afterEach(async () => {
  await app?.unmount()
  app = undefined
})

function plannerQueries(
  allTerms: TermId[] = [FALLBACK],
  placements: Record<string, unknown> = {}
) {
  return {
    workspaceOverview: (query: unknown, core: FakeCore) =>
      overviewFor(core.workspace, {
        term: (query as { term: string }).term || core.workspace.selectedTerm,
        allTerms,
        placements,
        coursesTerm: core.workspace.selectedTerm,
        selectedTerm: core.workspace.selectedTerm,
        currentTerm: core.workspace.currentTerm,
      }),
    planningWeek: (_query: unknown, core: FakeCore) => planningWeekFor(core.workspace),
    lectureList: (_query: unknown, core: FakeCore) => lectureListFor(core.workspace),
  }
}

/** Offering 202601740 as Isct-Data publishes it, the way Core answers it. */
const chemistryForSafety: SyllabusView = {
  summary: null,
  keywords: ['Laboratory Safety', 'Fire Service Act'],
  grading: [
    { label: 'Exercise problems in each class', percent: 30 },
    { label: 'a final exam', percent: 70 },
  ],
  passFail: false,
  gradingDiffers: false,
  prerequisites: 'No prerequisites are necessary.',
  lessons: [
    'Introduction to Laboratory Safety for Chemistry Students',
    'Fire extinguisher training',
    'Chemical Substance Management 1: Industrial Safety and Health Law, Fire Service Act',
    'Laboratory Waste Management Guide: Water Pollution and Sewerage Law; Waste Management Law',
    'Risk assessment for chemical hazards',
    'Chemical Substance and Global Environmental Issues',
    'Chemical Substance Management 2: Poisonous and Deleterious Substances Control Law, GHS label, Safety Data Sheet',
  ].map((topic) => ({ topic, work: null })),
  textbooks: [
    {
      title: 'To perform experiments safely',
      detail: 'Kagakudojin',
      isbn: [],
    },
  ],
  references: [],
  related: [{ code: 'LAS.E101', title: 'Environment and Safety' }],
  unread: ['references'],
  more: ['textbooks', 'officeHours'],
}

/** The planner over an empty quarter whose catalog holds one course. */
function mountPlanner(options: Partial<FakeCoreOptions> = {}): Promise<MountedApp> {
  return mountApp(
    {
      workspace: workspaceFixture(),
      queries: plannerQueries(),
      handle: finderHandler({ courses: [eligible] }),
      ...options,
    },
    { route: paths.timetable() }
  )
}

/** The keys of the conditions the person committed, as Core was asked. */
const committed = (core: FakeCore): string[] =>
  core.commands('finder_query').flatMap((call) => {
    const { action } = call.args.request as { action?: FinderAction | null }
    return action?.kind === 'commit' ? [action.key] : []
  })

/* ------------------------------------------------------------------ *
 * Searching and placing.
 * ------------------------------------------------------------------ */

describe('the course planner', () => {
  // The school's page is of use without the queue of courses beside it.
  it('opens registration even when the courses cannot be read, and leads back to the timetable', async () => {
    app = await mountPlanner({
      queries: {
        ...plannerQueries(),
        scheduledCourses: () => {
          throw new Error('Courses unreadable')
        },
      },
    })
    const { host } = app
    await click(await required(() => buttonByText(host, 'Register ↗'), 'Register'))
    const back = await required(
      () => host.querySelector<HTMLButtonElement>('[aria-label="Back to Timetable"]'),
      'the way back'
    )
    expect(document.body.textContent).toContain('Courses unreadable')
    await click(back)
    await settled(() => expect(app!.router.state.location.pathname).toBe('/timetable'))
  })

  it('navigates filter categories and conditions while keeping IME confirmation out of search', async () => {
    const options: FinderOptions = {
      courses: [eligible],
      suggestions: [
        { kind: 'text', key: 'teacher:Tanaka', count: 1 },
        { kind: 'text', key: 'room:W9', count: 1 },
      ],
    }
    app = await mountPlanner({
      handle: finderHandler(options),
    })
    const input = await enablePlanning(app)
    await typeInto(input, 'teacher:')
    await settled(() =>
      expect(app!.host.querySelectorAll('[role="option"]')).toHaveLength(2)
    )
    const key = (value: string, isComposing = false) =>
      press(input, value, { isComposing })
    await key('Enter', true)
    expect(
      app.core
        .commands('finder_query')
        .filter((call) => (call.args.request as { action?: unknown }).action)
    ).toEqual([])
    await key('Escape')
    expect(app.host.querySelectorAll('[role="option"]')).toHaveLength(0)
    await key('ArrowDown')
    await key('ArrowDown')
    await key('Tab')
    const conditions = () => committed(app!.core)
    await settled(() => expect(conditions()).toEqual(['room:W9']))
    options.suggestions = [{ kind: 'category', key: 'level:', label: 'Course level' }]
    await typeInto(input, 'level')
    await settled(() =>
      expect(app!.host.querySelector('[role="option"]')?.textContent).toContain(
        'Course level'
      )
    )
    await key('Enter')
    expect(input.value).toBe('level:')
    expect(conditions()).toHaveLength(1)
    options.suggestions = [
      {
        kind: 'condition',
        key: 'kyomu:graduate_level:live-600',
        condition: {
          type: 'official-level',
          key: 'kyomu:graduate_level:live-600',
          label: '600',
          values: [{ id: 'graduate_level', value: 'live-600' }],
        },
        count: -1,
      },
    ]
    await typeInto(input, 'level:6')
    await settled(() =>
      expect(app!.host.querySelector('[role="option"]')?.textContent).toContain('600')
    )
    await key('Tab')
    await settled(() => expect(conditions().at(-1)).toBe('kyomu:graduate_level:live-600'))
  })

  it('commits at once, shows the condition until Core answers, and searches a composition only when it ends', async () => {
    const { promise: gate, resolve: release } = deferred()
    const options: FinderOptions = {
      courses: [eligible],
      suggestions: [{ kind: 'text', key: 'graph', count: -1 }],
    }
    const answer = finderHandler(options)
    app = await mountPlanner({
      handle: (command, args, core) =>
        command === 'finder_query' &&
        (args.request as { action?: FinderAction }).action?.kind === 'commit'
          ? gate.then(() => answer(command, args, core))
          : answer(command, args, core),
    })
    const { host, core } = app
    const input = await enablePlanning(app)
    await typeInto(input, 'graph')
    await settled(() => expect(host.querySelectorAll('[role="option"]')).toHaveLength(1))
    await press(input, 'Enter')
    // Before Core answers: the field is empty, the list is closed and the
    // condition waits as a pill.
    expect(input.value).toBe('')
    expect(host.querySelectorAll('[role="option"]')).toHaveLength(0)
    expect(host.querySelector('[data-condition][aria-busy]')?.textContent).toBe('graph')
    await act(async () => {
      release()
      await gate
    })
    await settled(() => expect(pills(host)).toEqual(['Time graph']))
    expect(host.querySelector('[data-condition][aria-busy]')).toBeNull()

    // An IME composition is shown but not searched until it ends; the input
    // event a webview sends after the end does not search it again.
    const searches = () => core.commands('finder_query').length
    const before = searches()
    await act(async () => {
      input.dispatchEvent(new CompositionEvent('compositionstart', { bubbles: true }))
    })
    await typeInto(input, 'ぶつ')
    await typeInto(input, '物理')
    expect(searches()).toBe(before)
    await act(async () => {
      input.dispatchEvent(
        new CompositionEvent('compositionend', { bubbles: true, data: '物理' })
      )
    })
    await settled(() =>
      expect(core.commands('finder_query').at(-1)?.args.request).toMatchObject({
        input: '物理',
        keys: ['graph'],
      })
    )
    expect(searches()).toBe(before + 1)
    await typeInto(input, '物理')
    expect(searches()).toBe(before + 1)
  })

  it('searches only the stored catalog and renders a large result in batches of mounted rows', async () => {
    const courses = Array.from({ length: 1000 }, (_, index) =>
      offering(String(202600000 + index), `CSC.T${index}`, `Official course ${index}`)
    )
    app = await mountPlanner({
      handle: finderHandler({ courses }),
    })
    const searchInput = await enablePlanning(app, false)
    expect(app.host.querySelectorAll('.finderRow')).toHaveLength(0)
    expect(app.core.commands('finder_query')).toHaveLength(0)
    await act(async () => searchInput.focus())
    // The whole stored result is counted at once; rows mount in batches.
    await settled(() => expect(app!.host.textContent).toContain('Courses: 1000'))
    while (buttonByText(app.host, 'Load more courses')) {
      await click(buttonByText(app.host, 'Load more courses')!)
      expect(app.host.querySelectorAll('.finderRow').length).toBeLessThan(25)
    }
    expect(app.host.textContent).toContain('Official course 0')
    expect(app.host.textContent).not.toContain('Official course 999')
    const scroll = app.host.querySelector<HTMLElement>('.finderResults')!
    await act(async () => {
      scroll.scrollTo({ top: 999 * 96 })
    })
    await settled(() => expect(app!.host.textContent).toContain('Official course 999'))
    expect(app.host.querySelectorAll('.finderRow').length).toBeLessThan(25)
    expect(app.host.textContent).not.toContain('Load more courses')
    // Every search is the local finder query; nothing asks 教務Web.
    expect(
      app.core.calls.some((call) =>
        ['catalog_query', 'cancel_pull'].includes(call.command)
      )
    ).toBe(false)
    const queriesBeforeNavigation = app.core.commands('finder_query').length
    await click(buttonByText(app.host, 'Today')!)
    await click(buttonByText(app.host, 'Timetable')!)
    await required(
      () => app!.host.querySelector('#course-finder-input'),
      'fresh search panel'
    )
    expect(app.host.querySelectorAll('.finderRow')).toHaveLength(0)
    expect(app.core.commands('finder_query')).toHaveLength(queriesBeforeNavigation)
  })

  it("says the year's catalog is downloading while nothing is stored and shows each department as Core commits it", async () => {
    let stored: FinderCourse[] = []
    app = await mountPlanner({
      handle: (command, args, core) =>
        command === 'finder_query'
          ? finderPage({ courses: stored }, args.request as Record<string, unknown>, core)
          : undefined,
    })
    const searchInput = await enablePlanning(app, false)
    await act(async () => searchInput.focus())
    const year = await settled(() => {
      const request = app!.core.commands('finder_query')[0]?.args.request as
        { year: number } | undefined
      if (!request) throw new Error("the finder's first query is not ready")
      return request.year
    })
    await settled(() =>
      expect(app!.core.calls.map((call) => call.args.hint)).toContainEqual({
        kind: 'open',
        view: { kind: 'finder', year },
      })
    )
    const snapshot = (runs: unknown[]) =>
      emit(app!.core, 'sync-snapshot', syncSnapshot(runs.length + 1, runs, 'catalog'))
    await snapshot([
      {
        run: 'catalog',
        dataset: 'reference',
        label: { key: 'sync.dataset.reference', args: {} },
        priority: 'visible',
        done: 3,
        total: 40,
        current: null,
        scope: String(year),
        held: null,
        failure: null,
      },
    ])
    await settled(() =>
      expect(app!.host.querySelector('.courseFinder')!.textContent).toContain(
        `Downloading the ${year} course catalog`
      )
    )
    // Core commits the year's courses while the run goes on. Another year's
    // commit is not this finder's; the shown year's is queried at once.
    stored = [eligible]
    const queries = () => app!.core.commands('finder_query').length
    const before = queries()
    await act(async () =>
      app!.core.emit('catalog-changed', { year: year + 1, version: 1 })
    )
    expect(queries()).toBe(before)
    await act(async () => app!.core.emit('catalog-changed', { year, version: 2 }))
    await settled(() => {
      const finder = app!.host.querySelector('.courseFinder')!
      expect(finder.textContent).not.toContain('Downloading')
      expect(finder.querySelectorAll('.finderRow')).toHaveLength(1)
    })
  })

  it.each([
    { status: 'eligible', reason: '' },
    { status: 'unknown', reason: 'graduateCourseApprovalRequired' },
  ])(
    'shows an added course as saving until Core commits it ($status)',
    async ({ status, reason }) => {
      const gate = deferred()
      app = await mountPlanner({
        handle: finderHandler({
          courses: [eligible],
          recommended: { [eligible.code]: { group: 'B', mark: 'recommended' } },
          eligibility:
            status === 'unknown' ? { [eligible.id]: { status, reason } } : undefined,
        }),
        commands: {
          commit: async (_, core) => {
            await gate.promise
            core.publish(
              workspaceFixture({
                courses: [eligibleCourse],
                planItems: [planItemFor(eligibleCourse)],
              })
            )
            return core.commit()
          },
        },
      })
      const { host, core } = app
      await typeInto(await enablePlanning(app), 'graph')
      // The search and its results sit on the right of the timetable.
      const side = await find(host, '.coursesSide .courseFinder')
      await settled(() => expect(side.textContent).toContain('Graph Algorithms'))
      // The mark Core found in the study guide: ◎ required, ○ recommended.
      expect(side.querySelector('[data-recommended]')?.textContent).toBe('B ○')
      if (status === 'eligible')
        expect(side.querySelector('[data-course-marks]')?.textContent).toBe('B ○')
      expect(host.querySelector('.coursesLeft .ttCard')).not.toBeNull()
      // The panel is the whole search: no separate search field or add button.
      expect(side.querySelector('input[type="search"]')).toBeNull()
      expect(side.textContent).not.toMatch(/＋ Course|Filters/)

      const add = await required(
        () =>
          [...host.querySelectorAll<HTMLButtonElement>('[data-add-course]')].find(
            (button) => button.textContent === 'Add'
          ),
        'the row Add action'
      )

      expect(add.disabled).toBe(false)
      if (status === 'unknown')
        await settled(() =>
          expect(host.textContent).toContain(
            'Course approval after the research proposal presentation must be confirmed'
          )
        )
      await click(add)
      expect(sent(core, 'commit').intent).toMatchObject({
        kind: 'addCatalogCourses',
        offeringIds: [eligible.id],
      })
      const placed = () => host.querySelector('.finderRow [data-placed]')?.textContent
      expect(placed()).toBe('Added · saving')
      await act(async () => {
        gate.resolve()
        await gate.promise
      })
      await settled(() => expect(placed()).toBe('Added'))
      await settled(() => expect(timetableTitles(host)).toEqual(['Graph Algorithms']))
    }
  )

  it('replaces the time condition on a plain slot click and appends with the meta key', async () => {
    const { promise: held, resolve: release } = deferred()
    const answer = finderHandler({ courses: [eligible] })
    app = await mountPlanner({
      handle: (command, args, core) =>
        command === 'finder_query' &&
        (args.request as { action?: FinderAction }).action?.kind === 'toggleTime'
          ? held.then(() => answer(command, args, core))
          : answer(command, args, core),
    })
    const { host } = app
    await enablePlanning(app)

    // Weekdays only until the weekend is asked for, and Sunday never has a
    // pickable slot because classes run Monday to Saturday.
    expect(host.querySelectorAll('.ttCol')).toHaveLength(5)
    await click(await find(host, '[data-week-length]'))
    const columns = host.querySelectorAll('.ttCol')
    expect(columns).toHaveLength(7)
    expect(columns[6].querySelector('.ttSlot')).toBeNull()
    expect(columns[5].querySelector('.ttSlot')).not.toBeNull()

    // A plain slot click replaces the time condition; ⌘/Ctrl appends one.
    // The slot lights up before Core answers.
    const slot = (column: number) =>
      host.querySelectorAll('.ttCol')[column].querySelector('.ttSlot')
    await clickSlot(app, 1, false)
    expect(slot(1)?.getAttribute('aria-pressed')).toBe('true')
    expect(pills(host)).toEqual([])
    await act(async () => {
      release()
      await held
    })
    await settled(() => expect(pills(host)).toEqual(['Time 火1-2']))
    expect(slot(1)?.getAttribute('aria-pressed')).toBe('true')

    await clickSlot(app, 0, true)
    await settled(() => expect(pills(host)).toEqual(['Time 火1-2', 'Time 月1-2']))
  })

  it("opens a search result's details over the timetable", async () => {
    app = await mountPlanner({
      handle: finderHandler({ courses: [eligible, clashing] }, (command, args) =>
        command === 'course_syllabus' && args.url === clashing.syllabusUrl
          ? ({ kind: 'unwritten' } satisfies CourseSyllabus)
          : undefined
      ),
    })
    const { host } = app
    const input = await enablePlanning(app)
    await typeInto(input, 'graph')

    const row = await find<HTMLButtonElement>(host, '[data-course-details]')
    await click(row)

    const panel = await find(host, '.coursesLeft .coursesSidePanel .coursePanel')
    expect(panel.textContent).toContain('Graph Algorithms')
    // No structured syllabus is published for it: the school's page stands in.
    await settled(() =>
      expect(panel.querySelector('iframe[title="Official syllabus"]')).not.toBeNull()
    )
    // One the school has not written says so instead; its page is a switch away.
    await click(host.querySelectorAll('[data-course-details]')[1])
    await settled(() =>
      expect(host.querySelector('.coursePanel')?.textContent).toContain(
        'has not written this syllabus yet'
      )
    )
    expect(host.querySelector('.coursePanel iframe')).toBeNull()
    await click(segmentByText(host.querySelector('.coursePanel')!, 'School page'))
    expect(
      host.querySelector<HTMLAnchorElement>('.coursePanel [data-syllabus-frame] a')?.href
    ).toBe(clashing.syllabusUrl)
    // It covers the timetable rather than replacing it.
    expect(host.querySelector('.coursesLeft .ttCard')).not.toBeNull()
  })

  it("lists the quarter's courses until a search, and opens a placed course's details", async () => {
    const course = courseFor(eligible, {
      meetings: eligibleCourse.meetings.map((meeting) => ({
        ...meeting,
        room: 'W9-323',
      })),
    })
    app = await mountPlanner({
      workspace: workspaceFixture({
        courses: [course],
        planItems: [planItemFor(course)],
      }),
      queries: {
        ...plannerQueries(),
        courseDetail: {
          meetings: [
            { days: [2], periods: [7, 8], startTime: '15:25', endTime: '17:05' },
            { days: [5], periods: [7, 8], startTime: '15:25', endTime: '17:05' },
            // After the last teaching period, so Core has no clock for it.
            { days: [1], periods: [13, 14], startTime: '', endTime: '' },
          ].map((meeting) => ({ ...meeting, room: 'W9-323', roomLabel: 'W9-323' })),
          rooms: [
            {
              room: 'W9-323',
              label: 'W9-323',
              line: 'W9-323 · Ookayama West 9',
            },
          ],
          roomConflicts: [],
          lmsUrl: null,
          syllabusUrl: eligible.syllabusUrl,
        },
      },
      handle: finderHandler({ courses: [eligible] }, (command) =>
        command === 'course_syllabus'
          ? ({
              kind: 'structured',
              syllabus: chemistryForSafety,
            } satisfies CourseSyllabus)
          : undefined
      ),
    })
    const { host } = app
    const row = () => host.querySelector<HTMLButtonElement>('[data-roster-row]')
    // Over the timetable, so the row clicked stays in sight.
    const details = () =>
      host.querySelector('.coursesLeft .coursesSidePanel .coursePanel')
    // A course with no enrolment is marked, not passed off as taken.
    await settled(() => expect(row()?.textContent).toMatch(/Graph Algorithms.*Planned/))
    await click(row())
    // Two days at one time in one room are said once, and periods stand in for
    // a clock Core does not have.
    await settled(() =>
      expect(details()?.querySelector('dd')?.textContent).toBe(
        'Tue / Fri 15:25–17:05Mon Periods 13–14W9-323 · Ookayama West 9'
      )
    )
    // The published syllabus is laid out here instead of the school's page.
    const syllabus = await required(
      () => details()?.querySelector<HTMLElement>('.syllabus'),
      'the structured syllabus'
    )
    expect(syllabus.querySelector('iframe')).toBeNull()
    expect(syllabus.textContent).toMatch(/final exam70%/)
    expect(syllabus.textContent).not.toContain('GHS label')
    await click(buttonByText(syllabus, '+2 more'))
    expect(syllabus.textContent).toContain('GHS label')
    // What could not be read is said, never passed off as "none".
    expect(syllabus.textContent).toMatch(/Reference booksSome of this could not be read/)
    expect(syllabus.textContent).toMatch(/Textbooks \/ Office hours/)
    // The school's page is one switch away, and the choice outlives the panel.
    await click(segmentByText(details()!, 'School page'))
    expect(details()?.querySelector('.syllabus')).toBeNull()
    expect(details()?.querySelector('iframe[title="Official syllabus"]')).not.toBeNull()
    await click(details()!.querySelector('button[aria-label="Close"]'))
    await click(row())
    await settled(() => expect(details()?.querySelector('iframe')).not.toBeNull())
    await click(segmentByText(details()!, 'Arranged'))
    expect(details()?.querySelector('.syllabus')).not.toBeNull()
    await click(details()!.querySelector('button[aria-label="Close"]'))

    // A search takes the list's place, and closing it gives the list back.
    await enablePlanning(app)
    await settled(() => expect(host.querySelector('.finderRow')).not.toBeNull())
    expect(row()).toBeNull()
    const side = host.querySelector('.coursesSide .courseFinder')!
    await click(side.querySelector(':scope > header button[aria-label="Close"]'))
    expect(row()).not.toBeNull()
    expect(host.querySelector('.finderRow, [data-condition]')).toBeNull()
    await enablePlanning(app)

    const block = await find<HTMLButtonElement>(host, '.ttBlock.course')
    expect(block.title).toContain('W9-323')
    expect(block.title).toContain('15:25–17:05')
    await click(block)

    // A block's details open over the other side, clear of the timetable.
    const panel = await find(host, '.coursesSide .coursesSidePanel .coursePanel')
    expect(details()).toBeNull()
    expect(panel.textContent).toContain('Graph Algorithms')
    // Planning only: materials and assignments are read in Lectures.
    expect(panel.querySelector('[role="tab"]')).toBeNull()
    // The search stays behind the panel, and a click on a block never removes it.
    expect(host.querySelector('.coursesSide .courseFinder')).not.toBeNull()
    expect(host.querySelector('.ttBlock.course')).not.toBeNull()

    const toLectures = panel.querySelector('button[aria-label="Open in Lectures"]')
    if (!toLectures) throw new Error('the Open in Lectures action is missing')
    await click(toLectures)
    await until(() => expect(window.location.hash).toBe(`#${paths.lectures(course.id)}`))
  })
})

/* ------------------------------------------------------------------ *
 * Eligibility.
 * ------------------------------------------------------------------ */

/** The finder's last button: it adds every chosen course. */
const finderAddSelected = (host: HTMLElement) =>
  host.querySelector<HTMLButtonElement>('.courseFinder > footer > button:last-of-type')

describe('course eligibility', () => {
  it('keeps the chosen course selected and withholds Undo when the add fails', async () => {
    app = await mountPlanner({
      handle: finderHandler({ courses: [eligible] }, (command, args) => {
        if (command === 'commit') {
          const intent = args.intent as { kind: string }
          if (intent.kind === 'addCatalogCourses') throw new Error('write failed')
        }
        return undefined
      }),
    })
    const { host } = app
    const input = await enablePlanning(app)
    await typeInto(input, 'graph')

    const selected = await find<HTMLInputElement>(host, `#finder-${eligible.id}`)
    await click(selected)
    const addSelected = await required(
      () => finderAddSelected(host),
      "the finder's Add button"
    )
    await click(addSelected)

    await settled(() =>
      expect(host.querySelector('.courseFinder [role="alert"]')?.textContent).toContain(
        'write failed'
      )
    )
    // The row is offered again and the choice survives, so it can be retried.
    expect(host.querySelector('.finderRow [data-add-course]')?.textContent).toBe('Add')
    expect(selected.checked).toBe(true)
    expect(host.querySelector('.courseFinder > footer')?.textContent).toContain(
      '1 selected'
    )
    // Nothing was committed, so there is nothing to undo.
    expect(buttonByText(host, 'Undo')).toBeUndefined()
    expect(finderAddSelected(host)?.disabled).toBe(false)
  })

  it('shows a first-year upper-level course but disables every way of adding it', async () => {
    const eligibility = {
      [eligible.id]: {
        status: 'ineligible',
        reason: 'undergraduateFirstYearUpperLevel',
      },
    }
    app = await mountPlanner({
      handle: finderHandler({
        courses: [eligible],
        widened: [hidden],
        eligibility,
      }),
    })
    const { host } = app
    const input = await enablePlanning(app)
    await typeInto(input, 'graph')

    const checkbox = await find<HTMLButtonElement>(host, `#finder-${eligible.id}`)
    const add = await find<HTMLButtonElement>(host, '[data-add-course]')
    expect(checkbox.disabled).toBe(true)
    expect(add.disabled).toBe(true)
    expect(host.textContent).toContain(
      'Not available to regular first-year undergraduate students'
    )
    expect(finderAddSelected(host)?.disabled).toBe(true)

    // Asking for unavailable courses widens the query — a course Core would
    // otherwise leave out appears — but adds nothing to the timetable.
    const show = await findButton(host, 'Show unavailable courses')
    await click(show)
    await settled(() =>
      expect(buttonByText(host, 'Hide unavailable courses')).toBeDefined()
    )
    await settled(() => expect(host.textContent).toContain('Only When Shown'))
    expect(add.disabled).toBe(true)
  })
})

/* ------------------------------------------------------------------ *
 * Clashes.
 * ------------------------------------------------------------------ */

describe('a clashing course', () => {
  it('explains a placed clash where the course is clicked and offers every way out', async () => {
    const sectioned = { ...clashingCourse, code: 'CSC.T999-02' }
    const workspace = workspaceFixture({
      courses: [eligibleCourse, sectioned],
      planItems: [planItemFor(eligibleCourse), planItemFor(sectioned)],
    })
    // Core names each side of the clash; the shell only renders it.
    const conflicts = [
      [eligibleCourse.id, sectioned.id, sectioned.title],
      [sectioned.id, eligibleCourse.id, eligibleCourse.title],
    ].map(([courseId, withCourseId, withTitle]) => ({
      courseId,
      day: 2,
      startTime: '10:45',
      endTime: '12:25',
      withCourseId,
      withTitle,
    }))
    app = await mountPlanner({
      workspace,
      queries: {
        // Only the other course is a draft the person can take off here.
        ...plannerQueries([FALLBACK], {
          [sectioned.id]: {
            canRemovePlan: true,
            owned: false,
            timetable: null,
          },
        }),
        planningWeek: (_query: unknown, core: FakeCore) =>
          planningWeekFor(core.workspace, { conflictCount: 1, conflicts }),
      },
    })
    const { host, core } = app
    const panel = () => host.querySelector('.coursesSide .coursePanel')
    const notice = () => panel()?.querySelector('[data-course-conflict]')
    const button = (label: string) =>
      [...(notice()?.querySelectorAll('button') ?? [])].find(
        (node) => node.textContent?.trim() === label
      )

    // The header count is a way in, not just a number.
    await click(await find<HTMLButtonElement>(host, '[data-conflicts]'))
    await settled(() =>
      expect(panel()?.querySelector('header h2')?.textContent).toBe('Graph Algorithms')
    )
    expect(notice()?.textContent).toContain('Clashing Lecture')
    expect(notice()?.textContent).toContain('10:45–12:25')

    await click(button('Remove')!)
    expect(core.intentsOf('removeCatalogPlans')[0]).toMatchObject({
      courseIds: [sectioned.id],
    })
    expect(panel()?.querySelector('header h2')?.textContent).toBe('Graph Algorithms')

    await click(button('Open')!)
    await settled(() =>
      expect(panel()?.querySelector('header h2')?.textContent).toBe('Clashing Lecture')
    )
    expect(notice()?.textContent).toContain('Graph Algorithms')
    expect(button('Remove')).toBeUndefined()

    await click(button('Find another class time')!)
    await settled(() => expect(panel()).toBeNull())
    // Every class group shares the code without its "-02" class suffix.
    await settled(() =>
      expect(core.commands('finder_query').at(-1)?.args.request).toMatchObject({
        keys: ['CSC.T999'],
      })
    )
  })
})

/* ------------------------------------------------------------------ *
 * The course editor, reached from the timetable's course panel.
 * ------------------------------------------------------------------ */

const periodField = () =>
  document.querySelector<HTMLInputElement>('[role="combobox"][aria-label="Period"]')

/** The period shown. */
const periodText = () => periodField()?.value

/** A course the person made, with one Monday meeting. */
function meetingCourse(
  meeting: Pick<Course['meetings'][number], 'periods' | 'startTime' | 'endTime'>
): Course {
  return {
    kind: 'course',
    termId: FALLBACK,
    code: 'CSC.T354',
    title: 'Parallel programming',
    instructor: 'Instructor',
    credits: 2,
    creditSplit: { lecture: 2, exercise: 0, lab: 0 },
    instructionLanguage: 'en',
    color: '#355ba7',
    meetings: [{ days: [1], room: 'W9-201', ...meeting }],
    source: { provider: 'manual' },
    id: 'course-1',
    editVersion: 'opened-course',
    rev: 1,
    updatedAt: '2026-10-15T00:00:00Z',
    updatedBy: 'test',
  } as Course
}

async function openEditorFor(
  course: Course,
  courseCheck?: CourseCheck
): Promise<MountedApp> {
  const mounted = await mountPlanner({
    workspace: workspaceFixture({
      courses: [course],
      planItems: [planItemFor(course)],
    }),
    // Core's placement actions for a course the person made.
    queries: {
      ...plannerQueries([FALLBACK], {
        [course.id]: {
          canRemovePlan: true,
          owned: true,
          timetable: { kind: 'manual', visible: true },
        },
      }),
      ...(courseCheck && { courseCheck }),
    },
  })
  await click(await find<HTMLButtonElement>(mounted.host, '.ttBlock.course'))
  const panelEdit = await findButton(
    await find(mounted.host, '.coursePanel > footer'),
    'Edit'
  )
  // Activated from the keyboard: jsdom has no layout, so a synthetic
  // pointerdown lands on the panel separator and takes focus first.
  panelEdit.focus()
  await act(async () => panelEdit.click())
  await required(periodField, 'the course editor')
  return mounted
}

/** Renames the course and saves, returning the intent the host recorded. */
async function saveEditor(core: FakeCore, selectValue?: string) {
  const title = document.querySelector<HTMLInputElement>(
    '[role="dialog"] input[required]'
  )
  if (!title) throw new Error('the title field is not ready')
  await typeInto(title, 'Renamed course')
  if (selectValue) {
    await chooseOption(periodField()!, selectValue)
  }
  await click(await findButton(await find(document, '[role="dialog"] footer'), 'Save'))
  return settled(() => {
    const intent = core.intentsOf('saveCourse')[0] as {
      draft: {
        title: string
        meetings: { periods: number[]; startTime: string; endTime: string }[]
      }
    }
    expect(intent).toBeDefined()
    return intent
  })
}

describe('the course editor', () => {
  it.each([
    [[1, 2, 3, 4], '08:50', '12:25', '1-4 · 08:50–12:25', undefined],
    [[], '09:10', '10:20', 'Custom time', undefined],
    [[1, 2], '08:50', '10:30', '1-2', undefined],
    [[1, 2, 3, 4], '08:50', '12:25', '1-4 · 08:50–12:25', 'custom'],
  ] satisfies [number[], string, string, string, string | undefined][])(
    'saves the meeting %j from %s to %s (%s, selection %s)',
    async (periods, startTime, endTime, label, selection) => {
      app = await openEditorFor(meetingCourse({ periods, startTime, endTime }))
      if (periods.length) expect(periodText()).toContain(label)
      else expect(periodText()).toBe(label)
      const { draft } = await saveEditor(app.core, selection)
      expect(draft.title).toBe('Renamed course')
      expect(draft.meetings[0]).toMatchObject({
        periods: selection ? [] : periods,
        startTime,
        endTime,
      })
    }
  )

  it("shows what Core finds wrong with a meeting in that meeting's row", async () => {
    // Core counts the meetings it was sent; the row without weekdays was not.
    const course = meetingCourse({
      periods: [],
      startTime: '10:20',
      endTime: '09:10',
    })
    const [meeting] = course.meetings
    app = await openEditorFor(
      { ...course, meetings: [{ ...meeting, days: [] }, meeting] },
      { problem: 'times', meeting: 0 }
    )
    const drawer = await find<HTMLElement>(document, '[role="dialog"]')
    await click(await findButton(drawer, 'Save'))
    const alert = await until(() => {
      const node = drawer.querySelector<HTMLElement>('[role="alert"]')
      if (!node) throw new Error('the problem is not shown')
      return node
    })
    expect(alert.textContent).toBe('A meeting must end after it starts.')
    const ends = [...drawer.querySelectorAll<HTMLInputElement>('[aria-label="Ends"]')]
    expect(ends).toHaveLength(2)
    expect(ends[1].closest('fieldset > div > div')?.contains(alert)).toBe(true)
    expect(document.activeElement).toBe(ends[1])
    expect(app.core.intentsOf('saveCourse')).toHaveLength(0)
    await press(drawer, 'Escape')
    await until(() => expect(document.querySelector('[role="dialog"]')).toBeNull())
  })

  it("sets an intensive course's dates in its one editor, and sends them once", async () => {
    const course = { ...eligibleCourse, meetings: [], editVersion: 'opened-course' }
    const days = [{ date: '2027-02-01', periods: [1, 6] as [number, number] }]
    let refuseCourse = true
    app = await mountPlanner({
      workspace: workspaceFixture({
        courses: [course],
        planItems: [planItemFor(course)],
      }),
      queries: {
        ...plannerQueries([FALLBACK], {
          [course.id]: { canRemovePlan: true, owned: false, timetable: null },
        }),
        intensiveDays: days,
      },
      apply: (intent) => {
        if (intent.kind !== 'saveCourse' || !refuseCourse) return
        refuseCourse = false
        throw new Error('refused')
      },
    })
    const { host, core } = app
    await click(await find<HTMLElement>(host, '[data-roster-row]'))
    const foot = await find<HTMLElement>(host, '.coursePanel > footer')
    const labels = [...foot.querySelectorAll('button')].map((node) => node.textContent)
    expect(labels).toEqual(['Edit', 'Remove'])

    await click(await findButton(foot, 'Edit'))
    const drawer = await find<HTMLElement>(document, '[role="dialog"]')
    // The weekly times are the school's, and it has none.
    expect(periodField()).toBeNull()
    const [from, to] = drawer.querySelectorAll<HTMLInputElement>('input[type="date"]')
    await typeInto(from, '2027-02-01')
    await typeInto(to, '2027-02-01')
    await click(await findButton(drawer, 'Save'))
    await until(() =>
      expect(drawer.querySelector('[role="alert"]')?.textContent).toBe(
        'Set at least one class date.'
      )
    )
    expect(core.intentsOf('saveIntensiveSchedule')).toHaveLength(0)

    await click(await findButton(drawer, 'Set every day in range'))
    await until(() => expect(drawer.textContent).toContain('2027-02-01'))
    await click(await findButton(drawer, 'Save'))
    await until(() => expect(core.intentsOf('saveCourse')).toHaveLength(1))
    await click(await findButton(drawer, 'Save'))
    await until(() => expect(document.querySelector('[role="dialog"]')).toBeNull())
    expect(core.intentsOf('saveCourse')).toHaveLength(2)
    expect(core.intentsOf('saveIntensiveSchedule')).toMatchObject([
      { courseId: course.id, draft: { from: '2027-02-01', to: '2027-02-01', days } },
    ])
  })

  it('returns focus to Edit when the editor is dismissed', async () => {
    // The Title field may take focus as the drawer commits, before Mantine
    // records where focus came from, so the drawer records it itself.
    app = await openEditorFor(
      meetingCourse({
        periods: [1, 2],
        startTime: '08:50',
        endTime: '10:30',
      })
    )
    const edit = [
      ...app.host.querySelectorAll<HTMLButtonElement>('.coursePanel > footer button'),
    ].find((button) => (button.textContent ?? '').trim() === 'Edit')!
    const drawer = document.querySelector<HTMLElement>('[role="dialog"]')!
    await until(() => expect(drawer.contains(document.activeElement)).toBe(true))

    await press(drawer, 'Escape')
    await until(() => expect(document.querySelector('[role="dialog"]')).toBeNull())
    await until(() => expect(document.activeElement).toBe(edit))
  })
})

/* ------------------------------------------------------------------ *
 * The year and quarter picker.
 * ------------------------------------------------------------------ */

describe('the year and quarter picker', () => {
  it('switches cached quarters before saving, coalesces bursts and restores a failed selection', async () => {
    const workspace = workspaceFixture()
    workspace.terms = TERMS
    workspace.selectedTerm = '2026-3Q'
    workspace.currentTerm = '2026-3Q'
    let failNextSelection = false
    let rejectSelection: ((error: Error) => void) | undefined
    const quarterCourse = (term: TermId) => ({
      ...meetingCourse({
        periods: [3, 4],
        startTime: '10:45',
        endTime: '12:25',
      }),
      id: term,
      termId: term,
      title: `Cached ${term}`,
    })
    app = await mountPlanner({
      workspace,
      queries: {
        ...plannerQueries(TERMS),
        planningWeek: (query: unknown) =>
          planningWeekFor({
            ...workspace,
            courses: [quarterCourse((query as { term: TermId }).term)],
          }),
      },
      handle: finderHandler({ courses: [eligible] }, (command) => {
        if (command === 'commit' && failNextSelection)
          return new Promise((_resolve, reject) => {
            rejectSelection = reject
          })
        return undefined
      }),
      apply: (intent, core) => {
        if (intent.kind === 'selectTerm')
          core.publish({
            ...core.workspace,
            selectedTerm: intent.termId as TermId,
          })
      },
    })
    const { host, core } = app

    const openYear = '[data-year] > [aria-expanded="true"]'
    const expanded = await find(host, openYear)
    expect(expanded.textContent).toBe('2026')

    // Hovering a year leaves the toolbar as it is; clicking opens the year
    // but must not select a quarter.
    const past = host.querySelector<HTMLElement>('[data-year="2025"]')!
    const hover = new Event('pointerover', { bubbles: true })
    Object.defineProperty(hover, 'pointerType', { value: 'mouse' })
    await act(async () => past.dispatchEvent(hover))
    expect(host.querySelector(openYear)?.textContent).toBe('2026')
    await click(past.querySelector<HTMLButtonElement>('[aria-expanded]')!)

    expect(host.querySelectorAll(openYear)).toHaveLength(1)
    expect(host.querySelector(openYear)?.textContent).toBe('2025')
    // The folded year still names the quarter shown.
    expect(host.querySelector('[data-year="2026"] > [aria-expanded]')?.textContent).toBe(
      '20263Q'
    )
    expect(
      core.intents.filter((candidate) => candidate.kind === 'selectTerm')
    ).toHaveLength(0)

    const quarter = await find<HTMLButtonElement>(host, '[aria-label="2025 2Q"]')
    // Pin only this gesture's clock so a busy native build cannot turn the
    // assertion about the first click into an assertion after the quiet window.
    vi.useFakeTimers({
      toFake: ['setTimeout', 'clearTimeout', 'performance', 'Date'],
    })
    try {
      await act(async () => {
        host.querySelector<HTMLButtonElement>('[aria-label="2025 1Q"]')!.click()
        host.querySelector<HTMLButtonElement>('[aria-label="2025 3Q"]')!.click()
        quarter.click()
      })
      expect(
        core.intents.filter((candidate) => candidate.kind === 'selectTerm')
      ).toHaveLength(1)
      // The last quarter is already selected while only the first has saved.
      expect(core.workspace.selectedTerm).toBe('2025-1Q')
      expect(
        host.querySelector('[aria-label="2025 2Q"]')?.getAttribute('aria-pressed')
      ).toBe('true')
      await act(async () => vi.advanceTimersByTimeAsync(100))
    } finally {
      vi.useRealTimers()
    }

    await settled(() =>
      expect(
        host.querySelector('[aria-label="2025 2Q"]')?.getAttribute('aria-pressed')
      ).toBe('true')
    )
    expect(
      core.intents
        .filter((candidate) => candidate.kind === 'selectTerm')
        .map((intent) => intent.termId)
    ).toEqual(['2025-1Q', '2025-2Q'])
    expect(host.querySelector(openYear)?.textContent).toBe('2025')
    failNextSelection = true
    await click(host.querySelector<HTMLButtonElement>('[aria-label="2025 4Q"]')!)
    await settled(() => expect(rejectSelection).toBeTypeOf('function'))
    expect(core.workspace.selectedTerm).toBe('2025-2Q')
    expect(
      host.querySelector('[aria-label="2025 4Q"]')?.getAttribute('aria-pressed')
    ).toBe('true')
    expect(timetableTitles(host)).toContain('Cached 2025-4Q')
    await act(async () => rejectSelection!(new Error('Selection save failed')))
    await settled(() =>
      expect(
        host.querySelector('[aria-label="2025 2Q"]')?.getAttribute('aria-pressed')
      ).toBe('true')
    )
    expect(timetableTitles(host)).toContain('Cached 2025-2Q')
  })
})
