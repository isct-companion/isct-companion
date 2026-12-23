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
  lectureListFor,
  required,
  shellQueries,
  timetableWeekFor,
  todayAgendaFor,
  until,
  workspaceFixture,
  type MountedApp,
} from "@tests/harness";
import { paths } from "@app/app/routes";
import { addCivilDays, civilWeekday, tokyoDate } from "@app/lib/civil-date";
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
 * Today's assignments and days.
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

describe("Today's days", () => {
  it("strings every day's classes out, and picks a day from the strip, its arrows or the deadline chart", async () => {
    const today = tokyoDate(new Date());
    const tomorrow = addCivilDays(today, 1);
    const workspace = lectureWorkspace();
    workspace.assignments.push(
      assignmentRow("due", "c1", "Due tomorrow", `${tomorrow}T03:00:00Z`),
      assignmentRow("sent", "c1", "Handed in", `${tomorrow}T04:00:00Z`),
    );
    const tasks = lectureTasks();
    const deadline = (at: string) => ({
      at,
      state: "remaining" as const,
      units: [{ unit: "days" as const, count: 1 }],
      countdownTone: "soon" as const,
      nextChangeAt: null,
    });
    tasks.deadlines = {
      due: deadline(`${tomorrow}T03:00:00Z`),
      sent: deadline(`${tomorrow}T04:00:00Z`),
    };
    tasks.today.dueTomorrowIds = ["due"];
    app = await mountApp(
      {
        workspace,
        queries: {
          ...shellQueries,
          taskView: tasks,
          todayAgenda: (query) =>
            todayAgendaFor(query, { tasks: structuredClone(tasks) }),
          // Core leaves an empty weekend out of a week.
          timetableWeeks: (query) => {
            const [week] = timetableWeekFor(query, (date) => [
              lectureBlock(`on ${date}`, date, "08:50", "10:30", "R3"),
            ]) as { agendas: unknown[] }[];
            return [{ ...week, agendas: week.agendas.slice(0, 5) }];
          },
        },
        handle: nativeNoise,
      },
      { route: paths.home() },
    );
    const { host } = app;
    const chosen = () =>
      host.querySelector(".stripDay.chosen .stripSession b")?.textContent;
    const step = (label: string) =>
      click(
        host.querySelector<HTMLButtonElement>(
          `[data-today-section="days"] [aria-label="${label}"]`,
        ),
      );
    const days = () => [...host.querySelectorAll<HTMLElement>(".stripDay")];
    await until(() =>
      expect(host.querySelectorAll(".stripSession").length).toBeGreaterThan(0),
    );
    // Whole weeks, weekends included, with today among them and chosen.
    expect(days().length % 7).toBe(0);
    const at = days().findIndex((day) => day.classList.contains("today"));
    expect(at).toBeGreaterThanOrEqual(0);
    expect(chosen()).toBe(`Course on ${today}`);
    // What is still to hand in stands in the chart on its day, a square in
    // its course's colour; what is handed in does not. The strip keeps to
    // classes.
    const bars = () => [
      ...host.querySelectorAll<HTMLElement>(".deadlineChart .deadlineBar"),
    ];
    await until(() =>
      expect(bars()[1]?.getAttribute("title")).toContain("Due tomorrow"),
    );
    expect(
      bars().map((bar) => bar.querySelectorAll(".deadlineStack > i").length),
    ).toEqual(bars().map((_, index) => (index === 1 ? 1 : 0)));
    expect(
      host.querySelector(".stripDay .dueRow, .stripDay b + small"),
    ).toBeNull();

    const drawn = days().map((day) => day.textContent);
    const monday = addCivilDays(today, 8 - civilWeekday(today));
    for (let date = today; date !== monday; date = addCivilDays(date, 1))
      await step("Next day");
    await until(() => expect(chosen()).toBe(`Course on ${monday}`));
    expect(days().map((day) => day.textContent)).toEqual(drawn);
    // Picking a day marks what is due then in the list beside the page,
    // from the strip and from the chart alike.
    const due = () => host.querySelector(".dayWork .dueRow")?.classList;
    expect(due()?.contains("onDay")).toBe(tomorrow === monday);
    await click(days()[at].querySelector(".stripPick"));
    await until(() => expect(chosen()).toBe(`Course on ${today}`));
    expect(due()?.contains("onDay")).toBe(false);
    await click(bars()[1]);
    await until(() => expect(chosen()).toBe(`Course on ${tomorrow}`));
    expect(due()?.contains("onDay")).toBe(true);
    expect(bars()[1].getAttribute("aria-pressed")).toBe("true");
  }, 20_000);
});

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
    for (const [id, title, dueAt] of [
      ["a3", "Overdue report", "2026-10-01T00:00:00Z"],
      ["a4", "Later report", "2026-12-01T00:00:00Z"],
      ["a5", "Handed-in report", "2026-10-02T00:00:00Z"],
    ])
      workspace.assignments.push(assignmentRow(id, "old", title, dueAt));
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

    // Core's groups, the overdue one last in its type's order.
    tasks.today.laterIds = ["a4"];
    tasks.today.dueThisWeekIds = ["a1"];
    tasks.today.pastRecentIds = ["a3"];
    // The full list also holds what is handed in.
    tasks.record.pastRecentIds = ["a5", "a3"];
    tasks.states = { a5: "submitted" };
    tasks.deadlines = {
      a3: {
        at: "2026-10-01T00:00:00Z",
        state: "overdue",
        units: [{ unit: "days", count: 1 }],
        countdownTone: "overdue",
        nextChangeAt: null,
      },
    };
    await act(async () => {
      mounted.core.emit("workspace-changed", {
        seq: mounted.core.commit().seq,
        source: "school-pull",
        changes: ["assignments"],
      });
    });
    // The chart puts what is overdue before the days; the list beside the
    // page hides it from its right-click menu.
    const overdue = await required(
      () => section.querySelector<HTMLElement>(".deadlineBar.overdue"),
      "the overdue column",
    );
    expect(overdue.getAttribute("title")).toContain("Overdue report");
    const first = await required(
      () =>
        [
          ...mounted.host.querySelectorAll<HTMLElement>(".dayWork .dueRow"),
        ].find((row) => row.textContent?.includes("Overdue report")),
      "the overdue row",
    );
    await act(async () => {
      first.dispatchEvent(
        new MouseEvent("contextmenu", { bubbles: true, cancelable: true }),
      );
    });
    await click(
      await required(
        () => document.querySelector<HTMLElement>('[role="menuitem"]'),
        "the assignment's hide item",
      ),
    );
    await until(() =>
      expect(mounted.core.intents).toContainEqual({
        kind: "setAssignmentMark",
        assignmentId: "a3",
        hidden: true,
      }),
    );
    const titles = (root: ParentNode, rows: string) =>
      [...root.querySelectorAll(`${rows} b`)].map((node) => node.textContent);
    await click(section.querySelector("header button"));
    await until(() => expect(window.location.hash).toContain(paths.lectures()));
    expect(mounted.host.querySelector(".lectureRow.hidden")).toBeNull();
    await until(() =>
      expect(titles(mounted.host, ".lectureList .lectureRow")[0]).toBe(
        "Overdue report",
      ),
    );
    expect(titles(mounted.host, ".lectureList .lectureRow")).not.toContain(
      "Handed-in report",
    );
    await click(
      [
        ...mounted.host.querySelectorAll<HTMLButtonElement>(
          ".lectureList .completed button",
        ),
      ][0],
    );
    expect(titles(mounted.host, ".lectureList .completed")).toEqual([
      "Handed-in report",
    ]);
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

describe("the lecture desk", () => {
  it("asks once about data accuracy and marks a session in the day strip from its right-click menu", async () => {
    const workspace = lectureWorkspace();
    delete workspace.settings.dataNoticeAcknowledgedAt;
    const today = tokyoDate(new Date());
    app = await mountApp(
      {
        workspace,
        queries: {
          ...shellQueries,
          timetableWeeks: (query) =>
            timetableWeekFor(query, (date) =>
              date === today
                ? [lectureBlock("now", today, "00:00", "23:59", "R3")]
                : [],
            ),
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
          ".stripDay.today .stripSession.course",
        ),
      "today's class in the strip",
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
});
