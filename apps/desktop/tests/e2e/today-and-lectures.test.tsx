// @vitest-environment jsdom
import { act } from "react";
import { afterEach, beforeAll, describe, expect, it } from "vitest";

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
  until,
  workspaceFixture,
  type MountedApp,
} from "@tests/harness";
import { paths } from "@app/app/routes";
import type { ExamView } from "@app/generated/persistence";
import { addCivilDays, tokyoDate } from "@app/lib/civil-date";
import type { Assignment, Course, TaskView, Workspace } from "@app/lib/model";

/**
 * Today and the lecture desk, driven through the real shell over a scripted
 * Core. Each test walks a path and checks where it ends: the route, or the
 * intents the shell committed. Which assignments Core groups where is Core's
 * task view (`crates/app-rules/src/tests/views.rs`); how the rows look is
 * the manual check DESKTOP-TODAY-LECTURE-ASSIGNMENTS.
 */

let app: MountedApp | undefined;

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
    { route: paths.home() },
  );
  await warm.unmount();
}, 180_000);

afterEach(async () => {
  await app?.unmount();
  app = undefined;
});

/* ------------------------------------------------------------------ *
 * Local helpers the harness does not provide.
 * ------------------------------------------------------------------ */

/** The native hide is not what these suites are about; answer it quietly. */
function nativeNoise(command: string): unknown {
  return command === "hide_school_web" ? true : undefined;
}

function courseRow(
  id: string,
  title: string,
  overrides: Partial<Course> = {},
): Course {
  return {
    kind: "course",
    id,
    termId: TERM,
    code: id.toUpperCase(),
    title,
    instructor: "",
    credits: 2,
    creditSplit: { lecture: 2, exercise: 0, lab: 0 },
    instructionLanguage: "ja",
    color: "#556b8d",
    meetings: [],
    source: { provider: "lms", externalId: id },
    rev: 1,
    updatedAt: "2026-10-05T00:00:00Z",
    updatedBy: DEVICE,
    ...overrides,
  };
}

function assignmentRow(
  id: string,
  courseId: string,
  title: string,
  dueAt: string,
  overrides: Partial<Assignment> = {},
): Assignment {
  return {
    kind: "assignment",
    id,
    courseId,
    title,
    details: "",
    dueAt,
    submission: "open",
    source: { provider: "lms", externalId: id },
    rev: 1,
    updatedAt: "2026-10-05T00:00:00Z",
    updatedBy: DEVICE,
    ...overrides,
  };
}

/** The scripted host's answer for the lecture workspace's single report. */
function lectureTasks(): TaskView {
  const view = emptyTaskView();
  view.today.dueThisWeekIds = ["a1"];
  view.record.dueThisWeekIds = ["a1"];
  view.byTerm[TERM] = view.record;
  view.pendingIds = ["a1"];
  return view;
}

/* ------------------------------------------------------------------ *
 * Today's assignments.
 * ------------------------------------------------------------------ */

async function mountToday(
  workspace: Workspace,
  tasks: TaskView,
): Promise<MountedApp> {
  const mounted = await mountApp(
    {
      workspace,
      queries: {
        ...shellQueries,
        taskView: tasks,
        todayAgenda: (query) =>
          todayAgendaFor(query, { tasks: structuredClone(tasks) }),
      },
      handle: nativeNoise,
    },
    { route: paths.home() },
  );
  app = mounted;
  return mounted;
}

async function assignmentsSection(mounted: MountedApp): Promise<HTMLElement> {
  return required(
    () =>
      mounted.host.querySelector<HTMLElement>(
        '[data-today-section="assignments"]',
      ),
    "the Today assignments section",
  );
}

describe("Today's assignments", () => {
  it("restores a previous quarter's hidden assignment from Today's full archive", async () => {
    const workspace = lectureWorkspace();
    workspace.courses.push(
      courseRow("old", "Linear algebra", { termId: "2026-2Q" }),
    );
    workspace.assignments.push(
      assignmentRow("a2", "old", "Quiz", "2026-08-01T00:00:00Z", {
        hidden: true,
      }),
    );
    const tasks = lectureTasks();
    tasks.record = { ...tasks.record, hiddenIds: ["a2"] };
    tasks.byTerm["2026-2Q"] = { ...emptyTaskView().record, hiddenIds: ["a2"] };
    tasks.today = emptyTaskView().today;
    const mounted = await mountToday(workspace, tasks);
    const section = await assignmentsSection(mounted);
    await required(
      () => section.querySelector(".uiEmpty"),
      "the initial agenda",
    );

    tasks.today.dueThisWeekIds = ["a1"];
    await act(async () => {
      mounted.core.emit("workspace-changed", {
        seq: mounted.core.commit().seq,
        source: "school-pull",
        changes: ["assignments"],
      });
    });
    // A piece of work is a row; its right-click menu hides it.
    const row = await required(
      () => section.querySelector<HTMLElement>(".workRow"),
      "the refreshed assignment",
    );
    await act(async () => {
      row.dispatchEvent(
        new MouseEvent("contextmenu", { bubbles: true, cancelable: true }),
      );
    });
    await click(
      await required(
        () => document.querySelector<HTMLElement>('[role="menuitem"]'),
        "the row's hide item",
      ),
    );
    await until(() =>
      expect(mounted.core.intents).toContainEqual({
        kind: "setAssignmentMark",
        assignmentId: "a1",
        hidden: true,
      }),
    );
    const all = await required(
      () =>
        [...section.querySelectorAll<HTMLButtonElement>("header button")].find(
          (button) => button.textContent?.includes("All assignments"),
        ),
      "the All assignments link",
    );
    await click(all);
    await until(() => expect(window.location.hash).toContain(paths.lectures()));
    expect(mounted.host.querySelector(".lectureRow.hidden")).toBeNull();
    const toggle = await required(
      () =>
        [
          ...mounted.host.querySelectorAll<HTMLButtonElement>(
            ".lectureList button",
          ),
        ].find((button) => button.textContent?.includes("Hidden assignments")),
      "the hidden-assignment toggle",
    );
    await click(toggle);
    const hidden = await required(
      () => mounted.host.querySelector<HTMLElement>(".lectureRow.hidden"),
      "the folded hidden assignment",
    );
    await click(hidden.querySelector("button"));
    await until(() =>
      expect(mounted.core.intents).toContainEqual({
        kind: "setAssignmentMark",
        assignmentId: "a2",
        hidden: false,
      }),
    );
  }, 20_000);
});

/* ------------------------------------------------------------------ *
 * The lecture desk.
 * ------------------------------------------------------------------ */

function lectureBlock(
  id: string,
  date: string,
  startTime: string,
  endTime: string,
  room: string,
) {
  return {
    key: `${id}-${date}-${startTime}`,
    id,
    kind: "course" as const,
    courseId: id,
    date,
    title: `Course ${id}`,
    subtitle: id.toUpperCase(),
    room,
    roomLabel: room,
    startTime,
    endTime,
    color: "#556b8d",
    // Core marks every running class "class" (`Occurrence.mark`).
    mark: "class" as const,
  };
}

function lectureWorkspace(): Workspace {
  const workspace = workspaceFixture({
    courses: [
      courseRow("now", "Course now"),
      courseRow("later", "Course later"),
      courseRow("friday", "Course friday"),
    ],
  });
  workspace.assignments = [
    assignmentRow("a1", "later", "Report", "2026-10-08T15:00:00Z"),
  ];
  return workspace;
}

function lectureRows(host: HTMLElement): HTMLElement[] {
  return [...host.querySelectorAll<HTMLElement>(".lectureList .lectureRow")];
}

async function readyLectureRows(host: HTMLElement): Promise<HTMLElement[]> {
  return required(() => {
    const rows = lectureRows(host);
    return rows.length >= 3 ? rows : undefined;
  }, "the lecture rows");
}

async function assignmentModeButton(
  host: HTMLElement,
): Promise<HTMLButtonElement> {
  return required(
    () =>
      [...host.querySelectorAll<HTMLButtonElement>(".lectureMode button")][1],
    "the Assignments mode",
  );
}

describe("Today's calendar", () => {
  it("rings the next class in the week that holds it, reached by arrow or date, over the work due", async () => {
    const today = tokyoDate(new Date());
    const later = addCivilDays(today, 14);
    const next = lectureBlock("c1", later, "10:45", "12:25", "M-124");
    app = await mountApp(
      {
        workspace: lectureWorkspace(),
        queries: {
          ...shellQueries,
          taskView: lectureTasks(),
          todayAgenda: (query) =>
            todayAgendaFor(query, {
              nextClass: next,
              tasks: {
                ...lectureTasks(),
                deadlines: {
                  a1: {
                    at: `${later}T23:59:00+09:00`,
                    state: "remaining",
                    units: [{ unit: "days", count: 14 }],
                    countdownTone: "normal",
                    nextChangeAt: null,
                  },
                },
              },
            }),
          // Each week holds the class on the weekday of the one Core names.
          timetableWeeks: (query) => {
            const { monday } = query as { monday: string };
            const date = [0, 1, 2, 3, 4, 5, 6]
              .map((offset) => addCivilDays(monday, offset))
              .find((day) => day === later);
            return [
              {
                monday,
                axis: DEFAULT_TIMETABLE_AXIS,
                agendas: [0, 1, 2, 3, 4, 5, 6].map((offset) => {
                  const day = addCivilDays(monday, offset);
                  return {
                    date: day,
                    occurrences: day === date ? [next] : [],
                    importantDates: [],
                    noClasses: false,
                  };
                }),
              },
            ];
          },
        },
        handle: nativeNoise,
      },
      { route: paths.home() },
    );
    const { host } = app;
    // This week does not hold it: nothing in it is ringed.
    await required(
      () => host.querySelector<HTMLElement>(".calendarWorkspace .ttGrid"),
      "this week's grid",
    );
    expect(host.querySelector(".ttBlock.lead")).toBeNull();
    expect(host.querySelector(".ttFoot")).toBeNull();
    // Today stays beside the week: only the lecture list folds away.
    expect(host.querySelector('.homePage [aria-label="Toggle sidebar"]')).toBe(
      null,
    );
    // Its own week rings it, and only it.
    for (const _ of [0, 1])
      await click(
        host.querySelector<HTMLElement>(
          `.calendarBar [aria-label="Next week"]`,
        ),
      );
    const ringed = await required(
      () => host.querySelector<HTMLElement>(".ttBlock.lead"),
      "the ringed class",
    );
    expect(ringed.textContent).toContain("Course c1");
    expect(host.querySelectorAll(".ttBlock.lead")).toHaveLength(1);
    // The work due that day stands under the last period in use, and the
    // evening row nobody has a class in is left out.
    expect(host.querySelector(".ttFoot .ttDueItem")?.textContent).toBe(
      "23:59Report",
    );
    expect(host.querySelector(".ttAxis > :last-child")?.textContent).toContain(
      "9-10",
    );
    // The way back shows only away from this week; a picked date leads there.
    const back = () =>
      buttonByText(host.querySelector(".calendarBar")!, "Back to this week");
    await click(back());
    await until(() => expect(host.querySelector(".ttBlock.lead")).toBeNull());
    expect(back()).toBeFalsy();
    const range = () =>
      host.querySelector<HTMLElement>('.calendarBar [title="Go to a date"]');
    const month = () => document.querySelector<HTMLElement>(".monthCalendar");
    // The date opens the month, and pressed again closes it.
    await click(range());
    await until(() => expect(month()).not.toBeNull());
    await click(range());
    await until(() => expect(month()).toBeNull());
    await click(range());
    await until(() => expect(month()).not.toBeNull());
    const day = () =>
      month()!.querySelector<HTMLElement>(`[data-day="${later}"] button`);
    if (!day()) await click(month()!.querySelector(".rdp-button_next"));
    await click(day());
    await until(() => expect(month()).toBeNull());
    await until(() =>
      expect(host.querySelectorAll(".ttBlock.lead")).toHaveLength(1),
    );
  });
});

describe("the lecture desk", () => {
  it("asks once about data accuracy and marks a calendar session from its right-click menu", async () => {
    const workspace = lectureWorkspace();
    delete workspace.settings.dataNoticeAcknowledgedAt;
    const today = tokyoDate(new Date());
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
                  occurrences: [
                    lectureBlock("now", today, "00:00", "23:59", "R3"),
                  ],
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
      { route: paths.home() },
    );
    const notice = await required(
      () => document.querySelector<HTMLElement>('[role="dialog"]'),
      "the data notice",
    );
    await click(
      [...notice.querySelectorAll<HTMLButtonElement>("button")].find(
        (button) => button.textContent === "I understand",
      )!,
    );
    await until(() =>
      expect(app!.core.intents).toContainEqual(
        expect.objectContaining({
          kind: "updateSettings",
          edited: expect.objectContaining({
            dataNoticeAcknowledgedAt: expect.any(String),
          }),
        }),
      ),
    );

    const block = await required(
      () =>
        app!.host.querySelector<HTMLElement>(
          ".calendarWorkspace .ttBlock.course",
        ),
      "a class on the calendar",
    );
    await act(async () => {
      block.dispatchEvent(
        new MouseEvent("contextmenu", {
          bubbles: true,
          cancelable: true,
          clientX: 40,
          clientY: 40,
        }),
      );
    });
    const cancel = await required(
      () =>
        [...document.querySelectorAll<HTMLElement>('[role="menuitem"]')].find(
          (item) => item.textContent?.includes("Mark as canceled"),
        ),
      "the session menu's cancel item",
    );
    await click(cancel);
    await until(() =>
      expect(app!.core.intents).toContainEqual({
        kind: "markSession",
        key: `now-${today}-00:00`,
        mark: "cancelled",
      }),
    );
  }, 30_000);

  it("opens only the chosen assignment, also after browsing another quarter", async () => {
    // Regression: the task view answers for the new quarter at once while that
    // quarter's courses are still loading, and the list read a missing course.
    const mounted = await mountApp(
      {
        workspace: lectureWorkspace(),
        queries: {
          ...shellQueries,
          lectureList: (_query, core) => ({
            ...lectureListFor(core.workspace),
            allTerms: [TERM, "2026-4Q"],
          }),
          taskView: lectureTasks(),
        },
        handle: nativeNoise,
      },
      { route: paths.lectures() },
    );
    app = mounted;
    await readyLectureRows(mounted.host);
    // The desk waits for a choice instead of opening a lecture on its own.
    expect(window.location.hash).toBe(`#${paths.lectures()}`);
    expect(mounted.core.intents).toEqual([]);
    await click(await assignmentModeButton(mounted.host));
    const work = () =>
      mounted.host.querySelectorAll(".lectureList button.lectureRow").length;
    await until(() => expect(work()).toBeGreaterThan(0));
    const quarter = await required(
      () =>
        mounted.host.querySelector<HTMLInputElement>(
          '.lectureTerm [role="combobox"]',
        ),
      "the quarter picker",
    );

    await chooseOption(quarter, "2026-4Q");
    await until(() => expect(work()).toBe(0));
    expect(mounted.host.querySelector(".pageError")).toBeNull();
    await chooseOption(quarter, TERM);
    const report = await required(
      () =>
        mounted.host.querySelector<HTMLButtonElement>(
          ".lectureList button.lectureRow",
        ),
      "the report in its original quarter",
    );
    await click(report);
    await until(() =>
      expect(window.location.hash).toContain(paths.lectures("later", "a1")),
    );
  }, 20_000);

  it("opens the work due on a lecture from its row, keeping the lectures listed", async () => {
    const tasks = lectureTasks();
    tasks.nearestByCourse = { later: "a1" };
    tasks.deadlines = {
      a1: {
        at: "2026-10-08T15:00:00Z",
        state: "remaining",
        units: [{ unit: "days", count: 2 }],
        countdownTone: "soon",
        nextChangeAt: null,
      },
    };
    const mounted = await mountApp(
      {
        workspace: lectureWorkspace(),
        queries: { ...shellQueries, taskView: tasks },
        handle: nativeNoise,
      },
      { route: paths.lectures() },
    );
    app = mounted;
    await readyLectureRows(mounted.host);
    await click(
      await required(
        () => mounted.host.querySelector<HTMLElement>(".lectureRowDue"),
        "the work due on a lecture",
      ),
    );
    await until(() =>
      expect(window.location.hash).toContain(paths.lectures("later", "a1")),
    );
    expect(lectureRows(mounted.host)).toHaveLength(3);
    expect(
      mounted.host.querySelector('.lectureRowMain[aria-current="true"]')
        ?.textContent,
    ).toContain("Course later");
  }, 20_000);
});

describe("exams", () => {
  it("opens an exam beside past exams, and leads on to its course and back", async () => {
    const schedule = {
      date: "2026-11-30",
      startTime: "10:45",
      endTime: "12:25",
      room: "",
    };
    const exam: ExamView = {
      ...schedule,
      id: "e1",
      key: "e1",
      kind: "exam",
      origin: "session",
      term: TERM,
      courseId: "later",
      autoLinked: false,
      code: "LATER",
      title: "Final of later",
      periods: [3, 4],
      roomLabel: "",
      color: "#556b8d",
      status: "scheduled",
      source: schedule,
      edited: false,
    };
    const mounted = await mountApp(
      {
        workspace: lectureWorkspace(),
        queries: {
          ...shellQueries,
          lectureList: (_query, core) => ({
            ...lectureListFor(core.workspace),
            exams: [exam],
            examGroups: { upcomingKeys: ["e1"], classKeys: [], endedKeys: [] },
          }),
          taskView: lectureTasks(),
        },
        handle: nativeNoise,
      },
      { route: paths.exam("e1", TERM) },
    );
    app = mounted;
    const { host } = mounted;
    const details = await required(
      () =>
        [...host.querySelectorAll<HTMLElement>(".myExamDetails")].find((pane) =>
          pane.textContent?.includes("Final of later"),
        ),
      "the exam the address names",
    );
    expect(host.querySelector(".rail .active")?.textContent).toBe("Exams");
    const shownView = () =>
      [...host.querySelectorAll<HTMLElement>(".pastExams")].find(
        (view) => view.dataset.active !== undefined,
      )!;
    expect(shownView().contains(details)).toBe(true);

    await click(buttonByText(details, "Lectures"));
    await until(() =>
      expect(window.location.hash).toContain(paths.lectures("later")),
    );
    // Lectures lists lectures and assignments; exams are the other page's.
    await readyLectureRows(host);
    expect(
      [...host.querySelectorAll(".lectureMode button")].map(
        (button) => button.textContent,
      ),
    ).toEqual(["Lectures", "Assignments"]);
    // Back on Exams the same exam is still open; the switch shows past exams.
    await click(buttonByText(host.querySelector(".rail")!, "Exams"));
    await until(() => expect(shownView().contains(details)).toBe(true));
    await click(buttonByText(shownView(), "Past exams"));
    await until(() => expect(shownView().contains(details)).toBe(false));
  }, 20_000);
});
