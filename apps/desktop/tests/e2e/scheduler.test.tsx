// @vitest-environment jsdom
import { act } from "react";
import { afterEach, describe, expect, it } from "vitest";
import {
  buttonByText,
  click,
  mountApp,
  overviewFor,
  emptyTaskView,
  planningWeekFor,
  lectureListFor,
  until,
  workspaceFixture,
  type FakeCore,
  type MountedApp,
} from "@tests/harness";
import { paths } from "@app/app/routes";
import type { PersonalEvent, ScheduledTask, Workspace } from "@app/lib/model";
import type { WorkspaceIntent } from "@app/lib/workspace-intents";

/* ------------------------------------------------------------------ *
 * Fixtures.
 * ------------------------------------------------------------------ */

const event: PersonalEvent = {
  id: "event-lab-meeting",
  editVersion: "opened-event",
  rev: 1,
  updatedAt: "2026-09-28T00:00:00.000Z",
  updatedBy: "device:test",
  kind: "event",
  termId: "2026-3Q",
  title: "Lab meeting",
  room: "W9",
  days: [2],
  startTime: "19:00",
  endTime: "20:00",
};

const DAILY_EXPORT: ScheduledTask = {
  id: "local-daily-export",
  rev: 3,
  updatedAt: "2026-09-29T00:00:00.000Z",
  updatedBy: "local-device",
  name: "Local daily export",
  action: "export",
  schedule: "FREQ=DAILY;BYHOUR=21;BYMINUTE=0",
  enabled: false,
};

/* ------------------------------------------------------------------ *
 * Local helpers the harness does not provide.
 * ------------------------------------------------------------------ */

/** Core's planning week with the event's block, so the timetable can show it. */
function planningWeekWithEvent(workspace: Workspace): Record<string, unknown> {
  const week = planningWeekFor(workspace) as {
    days: { day: number; blocks: Record<string, unknown>[] }[];
  };
  const tuesday = week.days.find((day) => day.day === 2);
  if (!tuesday) throw new Error("the planning week has no Tuesday");
  tuesday.blocks.push({
    key: `${event.id}-2`,
    id: event.id,
    kind: "event",
    date: "",
    title: event.title,
    room: event.room,
    roomLabel: event.room,
    startTime: event.startTime,
    endTime: event.endTime,
    color: "#8a887f",
  });
  return week;
}

function withTask(workspace: Workspace, task: ScheduledTask): Workspace {
  const next = structuredClone(workspace);
  next.scheduledTasks = next.scheduledTasks.map((row) =>
    row.id === task.id ? task : row,
  );
  return next;
}

/** The event editor renders in a portal, outside the mounted shell. */
function modal(): HTMLElement | null {
  return document.querySelector<HTMLElement>('[role="dialog"]');
}

function modalButton(label: string): HTMLButtonElement | undefined {
  const root = modal();
  return root ? buttonByText(root, label) : undefined;
}

function taskSwitch(host: HTMLElement): HTMLInputElement | null {
  return host.querySelector<HTMLInputElement>('[role="switch"]');
}

function applyTaskSwitch(intent: WorkspaceIntent, core: FakeCore) {
  if (intent.kind !== "setScheduledTaskEnabled") return;
  const task = core.workspace.scheduledTasks.find(
    (row) => row.id === intent.taskId,
  )!;
  core.publish(withTask(core.workspace, { ...task, enabled: intent.enabled }));
}

function intentsOfKind<T extends WorkspaceIntent["kind"]>(
  core: FakeCore,
  kind: T,
): Extract<WorkspaceIntent, { kind: T }>[] {
  return core.intents.filter((intent) => intent.kind === kind) as Extract<
    WorkspaceIntent,
    { kind: T }
  >[];
}

/** Opens the existing event the way a person does: its block in the planner. */
async function openEventEditor(app: MountedApp): Promise<void> {
  const block = await until(() => {
    const node = app.host.querySelector<HTMLButtonElement>(".ttBlock.event");
    if (!node) throw new Error("The event is not on the timetable.");
    return node;
  });
  await click(block);
  await until(() => {
    if (!modal()) throw new Error("The event editor did not open.");
    return true;
  });
}

async function openAutomation(app: MountedApp): Promise<void> {
  await until(() => {
    const toggle = taskSwitch(app.host);
    if (!toggle) throw new Error("The automation page has no task switch.");
    return toggle;
  });
}

/* ------------------------------------------------------------------ *
 * Suite state.
 * ------------------------------------------------------------------ */

let app: MountedApp | undefined;

/** The editor's Save as a person sees it: enabled. */
const enabledSave = () =>
  until(() => {
    const button = modalButton("Save");
    if (!button || button.disabled)
      throw new Error("The Save button is not enabled yet.");
    return button;
  });

afterEach(async () => {
  await app?.unmount();
  app = undefined;
});

function eventQueries() {
  return {
    workspaceOverview: (_query: unknown, core: FakeCore) =>
      overviewFor(core.workspace),
    planningWeek: (_query: unknown, core: FakeCore) =>
      planningWeekWithEvent(core.workspace),
    lectureList: (_query: unknown, core: FakeCore) =>
      lectureListFor(core.workspace),
  };
}

/* ------------------------------------------------------------------ *
 * The weekly event editor.
 * ------------------------------------------------------------------ */

describe("The weekly event editor", () => {
  // The editors live with the shell, not the planner: a person who opens an
  // event from Today before ever visiting Courses still gets the editor.
  it("opens from Today before the planner has been shown", async () => {
    const workspace = workspaceFixture();
    workspace.events = [event];
    const today = new Intl.DateTimeFormat("en-CA", {
      timeZone: "Asia/Tokyo",
      year: "numeric",
      month: "2-digit",
      day: "2-digit",
    }).format(new Date());

    app = await mountApp(
      {
        workspace,
        queries: {
          ...eventQueries(),
          todayAgenda: (query) => {
            const { now } = query as { now: string };
            return {
              date: today,
              today,
              week: [],
              rows: [
                {
                  status: "now",
                  highlighted: false,
                  occurrence: {
                    key: `${event.id}-${today}`,
                    id: event.id,
                    kind: "event",
                    courseId: null,
                    date: today,
                    title: event.title,
                    subtitle: null,
                    room: event.room,
                    roomLabel: event.room,
                    startTime: "00:00",
                    endTime: "23:59",
                    color: "#556b8d",
                  },
                },
              ],
              importantDates: [],
              calendarNotice: null,
              dayKind: "teachingDay",
              nextClass: null,
              exams: [],
              tasks: emptyTaskView(),
              nextBoundary: new Date(
                Date.parse(now) + 86_400_000,
              ).toISOString(),
            };
          },
        },
      },
      { route: paths.home() },
    );
    const { core } = app;

    const row = await until(() => {
      const node = app!.host.querySelector<HTMLButtonElement>(
        ".dayAgendaRow.event",
      );
      if (!node) throw new Error("Today does not show the event.");
      return node;
    });
    expect(app.host.querySelector(".quarterPage")).toBeNull();
    await click(row);
    await click(await enabledSave());

    await until(() => expect(intentsOfKind(core, "saveEvent")).toHaveLength(1));
    expect(intentsOfKind(core, "saveEvent")[0].editing).toEqual({
      id: event.id,
      version: event.editVersion,
    });
    await until(() => expect(modal()).toBeNull());
  }, 40_000);

  it("saves once when Save is pressed twice before the first save settles", async () => {
    const workspace = workspaceFixture();
    workspace.events = [event];

    app = await mountApp(
      { workspace, queries: eventQueries() },
      { route: paths.timetable() },
    );
    const { core } = app;

    await openEventEditor(app);
    const save = await enabledSave();

    // Two clicks in one frame, before React can render the busy state.
    act(() => {
      save.click();
      save.click();
    });
    expect(save.disabled).toBe(true);

    await until(() => expect(intentsOfKind(core, "saveEvent")).toHaveLength(1));
    const saved = intentsOfKind(core, "saveEvent")[0];
    expect(saved.editing).toEqual({ id: event.id, version: event.editVersion });
    expect(saved.termId).toBe(event.termId);
    expect(saved.draft).toEqual({
      title: event.title,
      room: event.room,
      days: event.days,
      startTime: event.startTime,
      endTime: event.endTime,
    });
    await until(() => expect(modal()).toBeNull());
  }, 40_000);

  it("reports a save Core rejects and accepts a later retry", async () => {
    const workspace = workspaceFixture();
    workspace.events = [event];
    let rejectFirst = true;

    app = await mountApp(
      {
        workspace,
        queries: eventQueries(),
        handle: (command) => {
          if (command === "mutate_workspace" && rejectFirst) {
            rejectFirst = false;
            throw new Error("Core rejected the save");
          }
          return undefined;
        },
      },
      { route: paths.timetable() },
    );
    const { core } = app;

    await openEventEditor(app);
    await click(await enabledSave());
    await until(() =>
      expect(
        modal()?.querySelector('[role="alert"]')?.textContent,
      ).toBeTruthy(),
    );
    expect(modal()).not.toBeNull();

    await click(modalButton("Save"));
    await until(() => expect(intentsOfKind(core, "saveEvent")).toHaveLength(1));
    await until(() => expect(modal()).toBeNull());
  }, 40_000);
});

/* ------------------------------------------------------------------ *
 * Scheduled tasks.
 * ------------------------------------------------------------------ */

describe("Scheduled tasks", () => {
  it("enables a task, runs it, and turns it off again", async () => {
    const workspace = workspaceFixture();
    workspace.scheduledTasks = [DAILY_EXPORT];
    const durable: ScheduledTask = {
      ...DAILY_EXPORT,
      enabled: true,
      rev: 4,
      updatedAt: "2026-09-29T12:00:01.000Z",
      lastOccurrenceAt: "2026-09-29T12:00:00.000Z",
      lastRunAt: "2026-09-29T12:00:01.000Z",
      lastResult: "Export completed",
    };

    app = await mountApp(
      {
        workspace,
        queries: {
          workspaceOverview: (_query, core) => overviewFor(core.workspace),
        },
        handle: (command, args, core) => {
          if (command === "run_scheduled_task" && args.id === durable.id) {
            core.publish(withTask(core.workspace, durable));
            core.emit("workspace-changed", {
              seq: core.commit().seq,
              source: "scheduler",
              changes: ["scheduled-tasks"],
            });
            return "Export completed";
          }
          return undefined;
        },
        apply: applyTaskSwitch,
      },
      { route: paths.settings("automation") },
    );
    const { host, core } = app;

    await openAutomation(app);

    await click(taskSwitch(host));
    await until(() =>
      expect(core.workspace.scheduledTasks[0]?.enabled).toBe(true),
    );

    await click(buttonByText(host, "Run now"));

    const enabledSwitch = await until(() => {
      expect(core.workspace.scheduledTasks[0]?.lastRunAt).toBe(
        durable.lastRunAt,
      );
      const toggle = taskSwitch(host);
      expect(toggle?.getAttribute("aria-checked")).toBe("true");
      return toggle;
    });
    await click(enabledSwitch);
    await until(() =>
      expect(core.workspace.scheduledTasks[0]?.enabled).toBe(false),
    );
  }, 40_000);
});
