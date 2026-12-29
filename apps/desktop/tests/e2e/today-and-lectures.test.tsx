// @vitest-environment jsdom
import { act } from 'react'
import { afterEach, beforeAll, describe, expect, it } from 'vitest'

import {
  DEVICE,
  TERM,
  click,
  chooseOption,
  emptyTaskView,
  mountApp,
  DEFAULT_TIMETABLE_AXIS,
  lectureListFor,
  buttonByText,
  required,
  shellQueries,
  todayAgendaFor,
  typeInto,
  until,
  workspaceFixture,
  type MountedApp,
  find,
} from '@tests/harness'
import { paths } from '@app/lib/paths'
import type {
  ExamAccount,
  ExamAction,
  ExamAnswer,
  ExamDocument,
  ExamView,
} from '@app/generated/persistence'
import { addCivilDays, tokyoDate } from '@app/lib/civil-date'
import type { Assignment, Course, TaskView, Workspace } from '@app/lib/model'

/**
 * Today and the lecture desk, driven through the real shell over a scripted
 * Core. Each test walks a path and checks where it ends: the route, or the
 * intents the shell committed. Which assignments Core groups where is Core's
 * task view (`crates/app-rules/src/tests/views.rs`); how the rows look is
 * the manual check DESKTOP-TODAY-LECTURE-ASSIGNMENTS.
 */

let app: MountedApp | undefined

/**
 * The shell's first import builds the whole App module graph, which takes far
 * longer than any single test's work. Paying it here keeps each `it` timeout
 * about the behaviour it protects; it also captures the bridge before any
 * suite code runs, exactly as the app's own entry point would.
 */
beforeAll(async () => {
  const warm = await mountApp(
    {
      workspace: workspaceFixture(),
      queries: shellQueries,
    },
    { route: paths.home() }
  )
  await warm.unmount()
}, 180_000)

afterEach(async () => {
  await app?.unmount()
  app = undefined
})

/* ------------------------------------------------------------------ *
 * Local helpers the harness does not provide.
 * ------------------------------------------------------------------ */

/** The native hide is not what these suites are about; answer it quietly. */
function nativeNoise(command: string): unknown {
  return command === 'hide_school_web' ? true : undefined
}

function courseRow(id: string, title: string, overrides: Partial<Course> = {}): Course {
  return {
    kind: 'course',
    id,
    termId: TERM,
    code: id.toUpperCase(),
    title,
    instructor: '',
    credits: 2,
    creditSplit: { lecture: 2, exercise: 0, lab: 0 },
    instructionLanguage: 'ja',
    color: '#556b8d',
    meetings: [],
    source: { provider: 'lms', externalId: id },
    rev: 1,
    updatedAt: '2026-10-05T00:00:00Z',
    updatedBy: DEVICE,
    ...overrides,
  }
}

function assignmentRow(
  id: string,
  courseId: string,
  title: string,
  dueAt: string,
  overrides: Partial<Assignment> = {}
): Assignment {
  return {
    kind: 'assignment',
    id,
    courseId,
    title,
    details: '',
    dueAt,
    submission: 'open',
    source: { provider: 'lms', externalId: id },
    rev: 1,
    updatedAt: '2026-10-05T00:00:00Z',
    updatedBy: DEVICE,
    ...overrides,
  }
}

/** The scripted host's answer for the lecture workspace's single report. */
function lectureTasks(): TaskView {
  const view = emptyTaskView()
  view.today.dueThisWeekIds = ['a1']
  view.todayIds = ['a1']
  view.record.dueThisWeekIds = ['a1']
  view.byTerm[TERM] = view.record
  view.pendingIds = ['a1']
  return view
}

/* ------------------------------------------------------------------ *
 * Today's assignments.
 * ------------------------------------------------------------------ */

async function mountToday(workspace: Workspace, tasks: TaskView): Promise<MountedApp> {
  const mounted = await mountApp(
    {
      workspace,
      queries: {
        ...shellQueries,
        taskView: tasks,
        todayAgenda: (query) => todayAgendaFor(query, { tasks: structuredClone(tasks) }),
      },
      handle: nativeNoise,
    },
    { route: paths.home() }
  )
  app = mounted
  return mounted
}

async function assignmentsSection(mounted: MountedApp): Promise<HTMLElement> {
  return find<HTMLElement>(mounted.host, '[data-today-section="assignments"]')
}

describe("Today's assignments", () => {
  it("restores a previous quarter's hidden assignment from Today's full archive", async () => {
    const workspace = lectureWorkspace()
    workspace.courses.push(courseRow('old', 'Linear algebra', { termId: '2026-2Q' }))
    workspace.assignments.push(
      assignmentRow('a2', 'old', 'Quiz', '2026-08-01T00:00:00Z', {
        hidden: true,
      })
    )
    const tasks = lectureTasks()
    tasks.record = { ...tasks.record, hiddenIds: ['a2'] }
    tasks.byTerm['2026-2Q'] = { ...emptyTaskView().record, hiddenIds: ['a2'] }
    tasks.today = emptyTaskView().today
    tasks.todayIds = []
    const mounted = await mountToday(workspace, tasks)
    const section = await assignmentsSection(mounted)
    await until(() => expect(section.textContent).toContain('Nothing due this week'))

    tasks.today.dueThisWeekIds = ['a1']
    tasks.todayIds = ['a1']
    await act(async () => {
      mounted.core.emit('workspace-changed', {
        seq: mounted.core.commit().seq,
        source: 'school-pull',
        changes: ['assignments'],
      })
    })
    // A piece of work is a row; its right-click menu marks and hides it.
    const choose = async (label: string) => {
      const row = await find(section, '.workRow')
      await act(async () => {
        row.dispatchEvent(
          new MouseEvent('contextmenu', { bubbles: true, cancelable: true })
        )
      })
      await click(
        await required(
          () =>
            [...document.querySelectorAll<HTMLElement>('[role="menuitem"]')].find(
              (item) => item.textContent === label
            ),
          label
        )
      )
    }
    await choose('Mark as done')
    await until(() =>
      expect(mounted.core.intents).toContainEqual({
        kind: 'setAssignmentMark',
        assignmentId: 'a1',
        done: true,
      })
    )
    await choose('Hide')
    await until(() =>
      expect(mounted.core.intents).toContainEqual({
        kind: 'setAssignmentMark',
        assignmentId: 'a1',
        hidden: true,
      })
    )
    const all = await required(
      () =>
        [...section.querySelectorAll<HTMLButtonElement>('header button')].find((button) =>
          button.textContent?.includes('All assignments')
        ),
      'the All assignments link'
    )
    await click(all)
    await until(() => expect(window.location.hash).toContain(paths.lectures()))
    expect(mounted.host.querySelector('[data-course-row="hidden"]')).toBeNull()
    const toggle = await required(
      () =>
        [...mounted.host.querySelectorAll<HTMLButtonElement>('.lectureList button')].find(
          (button) => button.textContent?.includes('Hidden assignments')
        ),
      'the hidden-assignment toggle'
    )
    await click(toggle)
    const hidden = await find<HTMLElement>(mounted.host, '[data-course-row="hidden"]')
    await click(hidden.querySelector('button'))
    await until(() =>
      expect(mounted.core.intents).toContainEqual({
        kind: 'setAssignmentMark',
        assignmentId: 'a2',
        hidden: false,
      })
    )
  }, 20_000)
})

/* ------------------------------------------------------------------ *
 * The lecture desk.
 * ------------------------------------------------------------------ */

function lectureBlock(
  id: string,
  date: string,
  startTime: string,
  endTime: string,
  room: string
) {
  return {
    key: `${id}-${date}-${startTime}`,
    id,
    kind: 'course' as const,
    courseId: id,
    date,
    title: `Course ${id}`,
    subtitle: id.toUpperCase(),
    room,
    roomLabel: room,
    startTime,
    endTime,
    color: '#556b8d',
    // Core marks every running class "class" (`Occurrence.mark`).
    mark: 'class' as const,
  }
}

function lectureWorkspace(): Workspace {
  const workspace = workspaceFixture({
    courses: [
      courseRow('now', 'Course now'),
      courseRow('later', 'Course later'),
      courseRow('friday', 'Course friday'),
    ],
  })
  workspace.assignments = [assignmentRow('a1', 'later', 'Report', '2026-10-08T15:00:00Z')]
  return workspace
}

function lectureRows(host: HTMLElement): HTMLElement[] {
  return [...host.querySelectorAll<HTMLElement>('.lectureList [data-course-row]')]
}

async function readyLectureRows(host: HTMLElement): Promise<HTMLElement[]> {
  return required(() => {
    const rows = lectureRows(host)
    return rows.length >= 3 ? rows : undefined
  }, 'the lecture rows')
}

async function assignmentModeButton(host: HTMLElement): Promise<HTMLInputElement> {
  return required(
    () =>
      host.querySelector<HTMLInputElement>(
        '[data-lecture-mode] input[value="assignments"]'
      ),
    'the Assignments mode'
  )
}

describe("Today's calendar", () => {
  it('rings the next class in the week that holds it, reached by arrow or date, over the work due', async () => {
    const today = tokyoDate(new Date())
    const later = addCivilDays(today, 14)
    const next = lectureBlock('c1', later, '10:45', '12:25', 'M-124')
    const workspace = lectureWorkspace()
    workspace.assignments.push(assignmentRow('a2', 'later', 'Quiz', `${later}T00:00:00Z`))
    const tasks = lectureTasks()
    tasks.today.dueThisWeekIds = ['a1', 'a2']
    tasks.todayIds = ['a1', 'a2']
    const dueAt = (time: string) => ({
      at: `${later}T${time}:00+09:00`,
      state: 'remaining' as const,
      units: [{ unit: 'days' as const, count: 14 }],
      countdownTone: 'normal' as const,
      nextChangeAt: null,
    })
    app = await mountApp(
      {
        workspace,
        queries: {
          ...shellQueries,
          taskView: lectureTasks(),
          todayAgenda: (query) =>
            todayAgendaFor(query, {
              nextClass: next,
              tasks: {
                ...tasks,
                deadlines: { a1: dueAt('23:59'), a2: dueAt('09:00') },
              },
            }),
          // Each week holds the class on the weekday of the one Core names.
          timetableWeeks: (query) => {
            const { monday } = query as { monday: string }
            const date = [0, 1, 2, 3, 4, 5, 6]
              .map((offset) => addCivilDays(monday, offset))
              .find((day) => day === later)
            return [
              {
                monday,
                axis: DEFAULT_TIMETABLE_AXIS,
                agendas: [0, 1, 2, 3, 4, 5, 6].map((offset) => {
                  const day = addCivilDays(monday, offset)
                  return {
                    date: day,
                    occurrences: day === date ? [next] : [],
                    importantDates: [],
                    noClasses: false,
                  }
                }),
              },
            ]
          },
        },
        handle: nativeNoise,
      },
      { route: paths.home() }
    )
    const { host } = app
    // This week does not hold it: nothing in it is ringed.
    await required(
      () => host.querySelector<HTMLElement>('.calendarWorkspace .ttGrid'),
      "this week's grid"
    )
    expect(host.querySelector('.ttBlock.lead')).toBeNull()
    expect(host.querySelector('.ttFoot')).toBeNull()
    // Today stays beside the week: only the lecture list folds away.
    expect(host.querySelector('[data-home-page] [aria-label="Toggle sidebar"]')).toBe(
      null
    )
    // Its own week rings it, and only it.
    for (const _ of [0, 1])
      await click(
        host.querySelector<HTMLElement>(`[data-week-tools] [aria-label="Next week"]`)
      )
    const ringed = await required(
      () => host.querySelector<HTMLElement>('.ttBlock.lead'),
      'the ringed class'
    )
    expect(ringed.textContent).toContain('Course c1')
    expect(host.querySelectorAll('.ttBlock.lead')).toHaveLength(1)
    // The work due that day stands under the last period in use, and the
    // evening row nobody has a class in is left out.
    expect(
      [...host.querySelectorAll('.ttFoot .ttDueItem')].map((item) => item.textContent)
    ).toEqual(['9:00Quiz', '23:59Report'])
    expect(host.querySelector('.ttAxis > :last-child')?.textContent).toContain('9-10')
    // The way back shows only away from this week; a picked date leads there.
    const back = () =>
      buttonByText(host.querySelector('[data-week-tools]')!, 'Back to this week')
    await click(back())
    await until(() => expect(host.querySelector('.ttBlock.lead')).toBeNull())
    expect(back()).toBeFalsy()
    const range = () =>
      host.querySelector<HTMLElement>('[data-week-tools] [aria-haspopup="dialog"]')
    const month = () => document.querySelector<HTMLElement>('.monthCalendar')
    // The date opens the month, and pressed again closes it.
    await click(range())
    await until(() => expect(month()).not.toBeNull())
    await click(range())
    await until(() => expect(month()).toBeNull())
    await click(range())
    await until(() => expect(month()).not.toBeNull())
    const day = () => month()!.querySelector<HTMLElement>(`[data-day="${later}"] button`)
    if (!day()) await click(month()!.querySelector('.rdp-button_next'))
    await click(day())
    await until(() => expect(month()).toBeNull())
    await until(() => expect(host.querySelectorAll('.ttBlock.lead')).toHaveLength(1))
  })
})

describe('the lecture desk', () => {
  it('asks once about data accuracy and marks a calendar session from its right-click menu', async () => {
    const workspace = lectureWorkspace()
    delete workspace.settings.dataNoticeAcknowledgedAt
    const today = tokyoDate(new Date())
    app = await mountApp(
      {
        workspace,
        queries: {
          ...shellQueries,
          timetableWeeks: (query) => [
            {
              monday: (query as { monday: string }).monday,
              axis: DEFAULT_TIMETABLE_AXIS,
              agendas: [
                {
                  date: today,
                  occurrences: [lectureBlock('now', today, '00:00', '23:59', 'R3')],
                  importantDates: [],
                  noClasses: false,
                },
              ],
            },
          ],
          taskView: lectureTasks(),
        },
        handle: nativeNoise,
      },
      { route: paths.home() }
    )
    const notice = await find<HTMLElement>(document, '[role="dialog"]')
    await click(
      [...notice.querySelectorAll<HTMLButtonElement>('button')].find(
        (button) => button.textContent === 'I understand'
      )!
    )
    await until(() =>
      expect(app!.core.intents).toContainEqual(
        expect.objectContaining({
          kind: 'updateSettings',
          edited: expect.objectContaining({
            dataNoticeAcknowledgedAt: expect.any(String),
          }),
        })
      )
    )

    const block = await required(
      () => app!.host.querySelector<HTMLElement>('.calendarWorkspace .ttBlock.course'),
      'a class on the calendar'
    )
    await act(async () => {
      block.dispatchEvent(
        new MouseEvent('contextmenu', {
          bubbles: true,
          cancelable: true,
          clientX: 40,
          clientY: 40,
        })
      )
    })
    const cancel = await required(
      () =>
        [...document.querySelectorAll<HTMLElement>('[role="menuitem"]')].find((item) =>
          item.textContent?.includes('Mark as canceled')
        ),
      "the session menu's cancel item"
    )
    await click(cancel)
    await until(() =>
      expect(app!.core.intents).toContainEqual({
        kind: 'markSession',
        key: `now-${today}-00:00`,
        mark: 'cancelled',
      })
    )
  }, 30_000)

  it('opens only the chosen assignment, also after browsing another quarter', async () => {
    // Regression: the task view answers for the new quarter at once while that
    // quarter's courses are still loading, and the list read a missing course.
    const mounted = await mountApp(
      {
        workspace: lectureWorkspace(),
        queries: {
          ...shellQueries,
          lectureList: (_query, core) => ({
            ...lectureListFor(core.workspace),
            allTerms: [TERM, '2026-4Q'],
          }),
          taskView: lectureTasks(),
        },
        handle: nativeNoise,
      },
      { route: paths.lectures() }
    )
    app = mounted
    await readyLectureRows(mounted.host)
    // The desk waits for a choice instead of opening a lecture on its own.
    expect(window.location.hash).toBe(`#${paths.lectures()}`)
    expect(mounted.core.intents).toEqual([])
    await click(await assignmentModeButton(mounted.host))
    const work = () =>
      mounted.host.querySelectorAll('.lectureList [data-course-row="assignment"] button')
        .length
    await until(() => expect(work()).toBeGreaterThan(0))
    const quarter = await find<HTMLInputElement>(
      mounted.host,
      '[data-quarter-select] [role="combobox"]'
    )

    await chooseOption(quarter, '2026-4Q')
    await until(() => expect(work()).toBe(0))
    expect(mounted.host.querySelector('.pageError')).toBeNull()
    await chooseOption(quarter, TERM)
    const report = await find<HTMLButtonElement>(
      mounted.host,
      '.lectureList [data-course-row="assignment"] button'
    )
    await click(report)
    await until(() =>
      expect(window.location.hash).toContain(paths.lectures('later', 'a1'))
    )
  }, 20_000)

  it('opens the work due on a lecture from its row, keeping the lectures listed', async () => {
    const tasks = lectureTasks()
    tasks.nearestByCourse = { later: 'a1' }
    tasks.deadlines = {
      a1: {
        at: '2026-10-08T15:00:00Z',
        state: 'remaining',
        units: [{ unit: 'days', count: 2 }],
        countdownTone: 'soon',
        nextChangeAt: null,
      },
    }
    const mounted = await mountApp(
      {
        workspace: lectureWorkspace(),
        queries: { ...shellQueries, taskView: tasks },
        handle: nativeNoise,
      },
      { route: paths.lectures() }
    )
    app = mounted
    await readyLectureRows(mounted.host)
    await click(
      await required(
        () => mounted.host.querySelector<HTMLElement>('[data-course-due]'),
        'the work due on a lecture'
      )
    )
    await until(() =>
      expect(window.location.hash).toContain(paths.lectures('later', 'a1'))
    )
    expect(lectureRows(mounted.host)).toHaveLength(3)
    expect(
      mounted.host.querySelector('[data-course-row] [aria-current="true"]')?.textContent
    ).toContain('Course later')
  }, 20_000)
})

describe('exams', () => {
  const schedule = {
    date: '2026-11-30',
    startTime: '10:45',
    endTime: '12:25',
    room: '',
  }
  const exam: ExamView = {
    ...schedule,
    id: 'e1',
    key: 'e1',
    kind: 'exam',
    origin: 'session',
    term: TERM,
    courseId: 'later',
    autoLinked: false,
    code: 'LATER',
    title: 'Final of later',
    periods: [3, 4],
    roomLabel: '',
    color: '#556b8d',
    status: 'scheduled',
    source: schedule,
    edited: false,
  }
  /** One sitting of the course's subject. */
  const paperOf = (code: string): ExamDocument => ({
    id: `paper-${code}`,
    subjects: [{ code, name: code }],
    teachers: [],
    allTeachers: true,
    academicYear: 2025,
    occasion: 'final',
    occasionText: '',
    occasionNumber: 0,
    variant: '',
    role: 'question',
    roleText: '',
    number: null,
    note: null,
    fileName: 'paper.bin',
    fileType: 'application/octet-stream',
  })
  const examShare = (
    status: ExamAccount['status'],
    action: ExamAction
  ): ExamAnswer | undefined => {
    switch (action.kind) {
      case 'account':
      case 'knownAccount':
        return {
          kind: 'account',
          value: {
            status,
            email: null,
            upload: { phase: 'idle', sent: 0, total: 0, cancellable: false },
          },
        }
      case 'courseSubject': {
        // The site knows no subject by this course's code.
        if (action.courseId === 'now') return { kind: 'subjects', value: [] }
        const code = action.courseId.toUpperCase()
        const document = paperOf(code)
        return {
          kind: 'subject',
          value: {
            subject: { code, name: code },
            rows: [],
            classId: null,
            webUrl: `https://example.invalid/${code}`,
            sets: [
              {
                ...document,
                mine: true,
                showTeachers: false,
                documents: [document],
              },
            ],
          },
        }
      }
      case 'open':
        return {
          kind: 'document',
          value: {
            document: paperOf('LATER'),
            path: 'C:/papers/paper.bin',
            downloaded: false,
            saved: false,
            offline: false,
            webUrl: 'https://example.invalid/paper',
            viewer: 'external',
            exportName: 'paper.bin',
          },
        }
      default:
        return undefined
    }
  }
  const mountExams = async (
    status: ExamAccount['status'],
    route: string
  ): Promise<MountedApp> => {
    app = await mountApp(
      {
        workspace: lectureWorkspace(),
        queries: {
          ...shellQueries,
          lectureList: (_query, core) => ({
            ...lectureListFor(core.workspace),
            exams: [exam],
            examGroups: { upcomingKeys: ['e1'], classKeys: [], endedKeys: [] },
          }),
          taskView: lectureTasks(),
        },
        handle: (command, args) => {
          if (command === 'exam_share')
            return examShare(status, args.action as ExamAction)
          if (command === 'exam_retain_file') return true
          if (command === 'exam_save_copy')
            return { name: 'paper.bin', path: 'C:/Downloads/paper.bin' }
          if (command === 'exam_open_file') return null
          return nativeNoise(command)
        },
      },
      { route }
    )
    return app
  }
  const page = (host: ParentNode) =>
    host.querySelector<HTMLElement>('[data-exams][data-active]')!

  const sections = (host: ParentNode) =>
    [...page(host).querySelectorAll('[data-exam-card]')].map((card) =>
      card.getAttribute('data-exam-card')
    )
  const details = (host: ParentNode) =>
    page(host)?.querySelector<HTMLElement>('.courseDetails')

  it('shows a card per course with its exam and past papers, those with neither behind one line at the end', async () => {
    const { host } = await mountExams('connected', paths.pastExams())
    const fold = await required(
      () =>
        [...page(host).querySelectorAll<HTMLElement>('button')].find((button) =>
          button.textContent?.startsWith('Hidden automatically')
        ),
      'the courses with nothing to show'
    )
    // The exam to come leads; its card says when, then how many papers.
    expect(sections(host)).toEqual(['course:later', 'course:friday'])
    const labels = (card: string) =>
      [
        ...page(host).querySelectorAll(`[data-exam-card="${card}"] .mantine-Badge-root`),
      ].map((label) => label.textContent)
    expect(labels('course:later')).toEqual([
      expect.stringMatching(/^11\/30 .*10:45$/),
      'Past exams: 1',
    ])
    expect(labels('course:friday')).toEqual(['Past exams: 1'])
    await click(fold)
    expect(sections(host)).toEqual(['course:later', 'course:friday', 'course:now'])

    // A press shows the course on the right, and unfolds nothing.
    await click(page(host).querySelector('[data-exam-card="course:friday"] button'))
    expect(details(host)?.textContent).toContain('Course friday')
    expect(sections(host)).toHaveLength(3)
  }, 20_000)

  it("shows an exam with its course's past papers, opens one in the system's application, and leads on to the course and back", async () => {
    const { host, core } = await mountExams('connected', paths.exam('e1', TERM))
    const pane = await required(
      () => (details(host)?.textContent?.includes('10:45') ? details(host) : null),
      'the exam the address names'
    )
    expect(host.querySelector('.rail [aria-current]')?.textContent).toBe('Past exams')
    await until(() => expect(pane.textContent).toContain('2025'))
    // A commit on this device asks the partner's site for nothing.
    const asked = () =>
      core
        .commands('exam_share')
        .filter(({ args }) => (args?.action as ExamAction).kind === 'courseSubject')
        .length
    const before = asked()
    await act(async () =>
      core.emit('workspace-changed', {
        seq: core.commit().seq,
        source: 'school-pull',
        changes: ['courses', 'assignments', 'settings'],
      })
    )
    expect(asked()).toBe(before)

    // A paper opens in the system's own application; the page stays as it is.
    const opened = { id: 'paper-LATER', path: 'C:/papers/paper.bin' }
    await click(buttonByText(pane, 'Questions'))
    await until(() =>
      expect(core.commands('exam_open_file').map(({ args }) => args)).toEqual([opened])
    )
    expect(details(host)).toBe(pane)
    // Its row's menu keeps a copy offline, then saves one to Downloads.
    await click(pane.querySelector('[aria-haspopup="menu"]'))
    await click(
      await required(
        () =>
          [...document.querySelectorAll<HTMLElement>('[role="menuitem"]')].find(
            (item) => item.textContent === 'Download'
          ),
        'Download in the menu'
      )
    )
    await until(() =>
      expect(core.commands('exam_save_copy').map(({ args }) => args)).toEqual([opened])
    )
    expect(core.commands('exam_retain_file')).toHaveLength(1)

    await click(buttonByText(pane, 'Lectures'))
    await until(() => expect(window.location.hash).toContain(paths.lectures('later')))
    // Lectures lists lectures and assignments; exams are the other page's.
    await readyLectureRows(host)
    expect(
      [...host.querySelectorAll('[data-lecture-mode] label')].map(
        (mode) => mode.textContent
      )
    ).toEqual(['Lectures', 'Assignments'])
    // Back on Past exams the same exam is still open.
    await click(buttonByText(host.querySelector('.rail')!, 'Past exams'))
    await until(() => expect(page(host).contains(pane)).toBe(true))

    // The lists that are not about one exam are a step away, and back.
    await click(buttonByText(page(host), 'My library'))
    expect(page(host).querySelector('h1')?.textContent).toBe('My library')
    await click(buttonByText(page(host), 'Past exams'))
    expect(page(host).querySelector('h1')?.textContent).toBe('Past exams')
  }, 20_000)

  it('opens a course with no exam at its past papers', async () => {
    const { host } = await mountExams('connected', paths.pastExams('friday'))
    await until(() => expect(details(host)?.textContent).toContain('2025'))
    expect(details(host)?.querySelector('h1')?.textContent).toContain('Course friday')
    expect(
      page(host).querySelector('[data-course-row][data-selected]')?.textContent
    ).toContain('Course friday')
  }, 20_000)

  it('shows the exams without an account, with the way to connect below', async () => {
    const { host, core } = await mountExams('disconnected', paths.pastExams())
    await until(() =>
      expect(page(host)?.querySelector('footer')?.textContent).toContain(
        'Connect ScienceTokyoExam'
      )
    )
    // The next exam shows by itself; nothing is asked of the service.
    expect(
      page(host).querySelector('[data-course-row][data-selected]')?.textContent
    ).toContain('Course later')
    expect(details(host)?.textContent).toContain('Final of later')
    // The other courses stand there too, with no number of papers.
    expect(sections(host)).toEqual(['course:later', 'course:now', 'course:friday'])
    expect(page(host).querySelector('[data-paper-count]')).toBeNull()
    expect(
      core
        .commands('exam_share')
        .map(({ args }) => (args?.action as ExamAction).kind)
        .filter((kind) => !['account', 'knownAccount', 'site'].includes(kind))
    ).toEqual([])
  }, 20_000)
})
