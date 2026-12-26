// @vitest-environment jsdom
import { act } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";

import {
  buttonByText,
  menuItems,
  click,
  chooseOption,
  courseFor,
  applySettings,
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
  find,
} from "@tests/harness";
import { paths } from "@app/app/routes";
import type {
  Condition,
  Factor,
  FinderAction,
  FinderCourse,
  FinderPage,
  FinderRowView,
  RowStanding,
} from "@app/generated/persistence";
import type { Course, TermId } from "@app/lib/model";
import type { WorkspaceIntent } from "@app/lib/workspace-intents";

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

const FALLBACK = "2026-3Q" as TermId;

/* ------------------------------------------------------------------ *
 * A scripted finder_query page, the way Core would build one.
 * ------------------------------------------------------------------ */

type FinderOptions = {
  courses: FinderCourse[];
  /** Rows the finder only returns once unavailable courses are asked for. */
  widened?: FinderCourse[];
  eligibility?: Record<string, { status: string; reason: string }>;
  recommended?: Record<string, { group: string; mark?: string }>;
  suggestions?: FinderPage["suggestions"];
  /** The catalog's year, when it is not the asked one's. */
  catalogYears?: FinderPage["catalogYears"];
  /** Another year's results, in place of `courses`. */
  byYear?: Record<number, FinderCourse[]>;
  /** Another search text's results, in place of `courses`. */
  byInput?: Record<string, FinderCourse[]>;
  /** Core's `oneClassOf` by offering id; the row's code by default. */
  oneClassOf?: Record<string, string[]>;
  /** A row's standing on the record or plan, by offering id; open by
   * default. */
  standings?: Record<string, RowStanding>;
};

function factorFor(key: string): Factor {
  // Core's quarter conditions; any other key stands for a time.
  const type = /^([1-4]Q|curr)$/.test(key) ? "quarter" : "time";
  const condition: Condition = { type, key, label: key, values: [] };
  return { type, alts: [condition] };
}

/** Mirrors the one thing Core decides for an action: the keys that follow. */
function keysAfterAction(
  keys: string[],
  action: FinderAction | null | undefined,
) {
  if (action?.kind === "commit") return [...new Set([...keys, action.key])];
  if (action?.kind !== "toggleTime") return keys;
  return action.append ? [...new Set([...keys, action.key])] : [action.key];
}

function finderPage(
  options: FinderOptions,
  request: Record<string, unknown>,
  core: FakeCore,
): FinderPage {
  const keys = (request.keys as string[] | undefined) ?? [];
  const includeIneligible = Boolean(request.includeIneligible);
  const action = request.action as FinderAction | null | undefined;
  const nextKeys = keysAfterAction(keys, action);
  const courses = [
    ...(options.byInput?.[String(request.input ?? "")] ??
      options.byYear?.[Number(request.year)] ??
      options.courses),
    ...(includeIneligible ? (options.widened ?? []) : []),
  ];
  const eligibility = options.eligibility ?? {};
  const placedOfferingIds = core.workspace.courses
    .map((row) => row.offeringId)
    .filter((id): id is string => !!id);
  const row = (course: FinderCourse): FinderRowView => {
    const verdict = eligibility[course.id];
    const placed = placedOfferingIds.includes(course.id);
    return {
      course,
      matched: [],
      placed,
      standing:
        verdict?.status === "ineligible"
          ? "ineligible"
          : placed
            ? "placed"
            : (options.standings?.[course.id] ?? "open"),
      terms: [],
      oneClassOf: options.oneClassOf?.[course.id] ?? [course.code],
      clashes: [],
      credits:
        course.credits.lecture + course.credits.exercise + course.credits.lab,
      ...(verdict && verdict.status !== "allowed"
        ? { eligibility: verdict as FinderRowView["eligibility"] }
        : {}),
      ...(options.recommended?.[course.code]
        ? { recommended: options.recommended[course.code] }
        : {}),
    };
  };
  // Core answers the class open in the syllabus panel from the year's
  // catalog, whatever the search finds.
  const opened = [
    ...(options.byYear?.[Number(request.year)] ?? options.courses),
    ...Object.values(options.byInput ?? {}).flat(),
    ...(options.widened ?? []),
  ].find((course) => course.id === request.opened);
  const offset = Number(request.offset ?? 0);
  const limit = Number(request.limit ?? 100);
  // Core lists the rows by how they stand and counts each group.
  const order = [
    "open",
    "clash",
    "placed",
    "planned",
    "awaiting",
    "passed",
    "ineligible",
  ];
  const rows = courses
    .map(row)
    .sort((a, b) => order.indexOf(a.standing) - order.indexOf(b.standing));
  const standings = order.flatMap((standing) => {
    const count = rows.filter((item) => item.standing === standing).length;
    return count ? [{ standing: standing as RowStanding, count }] : [];
  });
  return {
    context: {
      quarter: 3,
      recommended: options.recommended ?? {},
      departments: [],
    },
    factors: nextKeys.map(factorFor),
    duplicates: 0,
    keys: nextKeys,
    live: String(request.input ?? ""),
    suggestions: options.suggestions ?? [],
    total: courses.length,
    standings,
    offset,
    rows: rows.slice(offset, offset + limit),
    catalogYears:
      options.catalogYears ??
      (Array(4).fill(Number(request.year)) as FinderPage["catalogYears"]),
    stored: options.courses.length + (options.widened?.length ?? 0),
    ineligible: Object.values(eligibility).filter(
      (verdict) => verdict.status === "ineligible",
    ).length,
    // Core highlights the slots of the time conditions.
    activeSlots: nextKeys.flatMap((key) => {
      const time = /^([月火水木金土])(\d+)-(\d+)$/.exec(key);
      return time
        ? [`${"月火水木金土".indexOf(time[1]) + 1}:${time[2]}-${time[3]}`]
        : [];
    }),
    placedOfferingIds,
    commitKey: null,
    pasteHandled: false,
    pasted: [],
    opened: opened ? row(opened) : null,
    missingCodes: [],
    ineligibleCodes: [],
    levels: core.workspace.settings.finderLevels ?? "all",
    catalogVersion: 1,
    contentRevision: `${core.seq}`,
    reads: FINDER_READS,
    seq: 0,
  };
}

type Handle = (
  command: string,
  args: Record<string, unknown>,
  core: FakeCore,
) => unknown;

/** A `handle` answering `finder_query` from `options`, and `extra` the rest. */
const finderHandler =
  (options: FinderOptions, extra?: Handle): Handle =>
  (command, args, core) => {
    if (command === "finder_query")
      return finderPage(options, args.request as Record<string, unknown>, core);
    return extra?.(command, args, core);
  };

/* ------------------------------------------------------------------ *
 * Shell helpers.
 * ------------------------------------------------------------------ */

/**
 * Waits for the shell to settle. The default `until` timeout is 5 s, which is
 * too tight for a full-shell mount on a loaded machine.
 */
const settled = <T,>(check: () => T) => until(check, { timeout: 15_000 });

function timetableTitles(host: HTMLElement): string[] {
  return [
    ...new Set(
      [...host.querySelectorAll(".ttBlock b")].map(
        (node) => node.textContent ?? "",
      ),
    ),
  ];
}

/** The workstation timetable opens as the planner; waits for its search panel. */
async function enablePlanning(
  app: MountedApp,
  focus = true,
): Promise<HTMLInputElement> {
  const input = await find<HTMLInputElement>(app.host, "#course-finder-input");
  if (focus) await act(async () => input.focus());
  return input;
}

async function clickSlot(app: MountedApp, column: number, append: boolean) {
  const slots = app.host
    .querySelectorAll(".ttCol")
    [column].querySelectorAll<HTMLButtonElement>(".ttSlot");
  const slot = slots[0];
  if (!slot) throw new Error(`column ${column} has no pickable slot`);
  await act(async () => {
    slot.dispatchEvent(
      new MouseEvent("click", { bubbles: true, metaKey: append }),
    );
  });
}

function pills(host: HTMLElement): string[] {
  return textOf(host, ".finderPill").map((text) => text.replace(/×$/, ""));
}

/** The open menu's entry whose text starts with `text`. */
const menuItem = (text: string) =>
  menuItems().find((item) => item.textContent?.startsWith(text));

/** The intent the scripted host accepted, narrowed to the kind asked for. */
function recordedIntent<K extends WorkspaceIntent["kind"]>(
  core: FakeCore,
  kind: K,
): Extract<WorkspaceIntent, { kind: K }> {
  const intent = core.intentsOf(kind)[0];
  if (!intent) throw new Error(`no ${kind} intent was recorded`);
  return intent;
}

type PlanEdit = Extract<WorkspaceIntent, { kind: "editPlan" }>["edit"];
/** The plan edits of `kind` the planner committed, in order. */
function planEdits<K extends PlanEdit["kind"]>(
  core: FakeCore,
  kind: K,
): Extract<PlanEdit, { kind: K }>[] {
  return core
    .intentsOf("editPlan")
    .flatMap(({ edit }) =>
      edit.kind === kind ? [edit as Extract<PlanEdit, { kind: K }>] : [],
    );
}
function recordedEdit<K extends PlanEdit["kind"]>(core: FakeCore, kind: K) {
  const edit = planEdits(core, kind)[0];
  if (!edit) throw new Error(`no ${kind} plan edit was recorded`);
  return edit;
}

/* ------------------------------------------------------------------ *
 * Fixtures.
 * ------------------------------------------------------------------ */

const TERMS: TermId[] = [
  "2025-1Q",
  "2025-2Q",
  "2025-3Q",
  "2025-4Q",
  "2026-1Q",
  "2026-2Q",
  "2026-3Q",
  "2026-4Q",
];

const eligible = offering("202602421", "CSC.T252", "Graph Algorithms");
const eligibleCourse = courseFor(eligible);
const clashing = offering("202600009", "CSC.T999", "Clashing Lecture");
const clashingCourse = courseFor(clashing);
/** Only returned once unavailable courses are asked for. */
const hidden = offering("202609999", "CSC.X000", "Only When Shown");

let app: MountedApp | undefined;

afterEach(async () => {
  await app?.unmount();
  app = undefined;
});

function plannerQueries(
  allTerms: TermId[] = [FALLBACK],
  placements: Record<string, unknown> = {},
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
    planningWeek: (_query: unknown, core: FakeCore) =>
      planningWeekFor(core.workspace),
    lectureList: (_query: unknown, core: FakeCore) =>
      lectureListFor(core.workspace),
  };
}

/** The planner over an empty quarter whose catalog holds one course. */
function mountPlanner(
  options: Partial<FakeCoreOptions> = {},
): Promise<MountedApp> {
  return mountApp(
    {
      workspace: workspaceFixture(),
      queries: plannerQueries(),
      handle: finderHandler({ courses: [eligible] }),
      ...options,
    },
    { route: paths.timetable() },
  );
}

/** The keys of the conditions the person committed, as Core was asked. */
const committed = (core: FakeCore): string[] =>
  core.commands("finder_query").flatMap((call) => {
    const { action } = call.args.request as { action?: FinderAction | null };
    return action?.kind === "commit" ? [action.key] : [];
  });

/* ------------------------------------------------------------------ *
 * Searching and placing.
 * ------------------------------------------------------------------ */

describe("the course planner", () => {
  it("navigates filter categories and conditions while keeping IME confirmation out of search", async () => {
    const options: FinderOptions = {
      courses: [eligible],
      suggestions: [
        { kind: "text", key: "teacher:Tanaka", count: 1 },
        { kind: "text", key: "room:W9", count: 1 },
      ],
    };
    app = await mountPlanner({
      handle: finderHandler(options),
    });
    const input = await enablePlanning(app);
    await typeInto(input, "teacher:");
    await settled(() =>
      expect(app!.host.querySelectorAll('[role="option"]')).toHaveLength(2),
    );
    const key = async (value: string, composing = false) =>
      act(async () => {
        input.dispatchEvent(
          new KeyboardEvent("keydown", {
            key: value,
            bubbles: true,
            isComposing: composing,
          }),
        );
      });
    await key("Enter", true);
    expect(
      app.core
        .commands("finder_query")
        .filter((call) => (call.args.request as { action?: unknown }).action),
    ).toEqual([]);
    await key("Escape");
    expect(app.host.querySelectorAll('[role="option"]')).toHaveLength(0);
    // On a closed list Down only opens it, as typing does; the next Down goes
    // into the list and stops at its end, and Up from the first comes back
    // to the box rather than round to the last.
    const picked = () =>
      [...app!.host.querySelectorAll('[role="option"]')].findIndex(
        (option) => option.getAttribute("aria-selected") === "true",
      );
    await key("ArrowDown");
    expect(app.host.querySelectorAll('[role="option"]')).toHaveLength(2);
    expect(picked()).toBe(-1);
    await key("ArrowDown");
    expect(picked()).toBe(0);
    await key("ArrowUp");
    await key("ArrowUp");
    expect(picked()).toBe(-1);
    for (const _ of [1, 2, 3]) await key("ArrowDown");
    expect(picked()).toBe(1);
    await key("Tab");
    const conditions = () => committed(app!.core);
    await settled(() => expect(conditions()).toEqual(["room:W9"]));
    // A pick closes the list and leaves the box focused; a click on the box
    // opens it again, however many picks came before.
    expect(app.host.querySelectorAll('[role="option"]')).toHaveLength(0);
    await click(input);
    await settled(() =>
      expect(app!.host.querySelectorAll('[role="option"]')).toHaveLength(2),
    );
    options.suggestions = [
      { kind: "category", key: "level:", label: "Course level" },
    ];
    const categoryShown = () =>
      settled(() =>
        expect(
          app!.host.querySelector('[role="option"]')?.textContent,
        ).toContain("Course level"),
      );
    // Enter searches what was typed, not the first suggestion listed.
    await typeInto(input, "level");
    await categoryShown();
    await key("Enter");
    await settled(() => expect(conditions()).toEqual(["room:W9", "level"]));
    // Tab completes the word to the category it names.
    await typeInto(input, "level");
    await categoryShown();
    await key("Tab");
    expect(input.value).toBe("level:");
    expect(conditions()).toHaveLength(2);
    options.suggestions = [
      {
        kind: "condition",
        key: "kyomu:graduate_level:live-600",
        condition: {
          type: "official-level",
          key: "kyomu:graduate_level:live-600",
          label: "600",
          values: [{ id: "graduate_level", value: "live-600" }],
        },
        count: -1,
      },
    ];
    await typeInto(input, "level:6");
    await settled(() =>
      expect(app!.host.querySelector('[role="option"]')?.textContent).toContain(
        "600",
      ),
    );
    await key("Tab");
    await settled(() =>
      expect(conditions().at(-1)).toBe("kyomu:graduate_level:live-600"),
    );

    // Left from the start of the text moves onto the pills; Backspace removes
    // the one moved to and goes on leftwards, Right comes back to the text,
    // and there Backspace removes the rightmost.
    const { host, core } = app;
    const focused = () =>
      host.querySelector(".finderPill[data-focused]")?.textContent ?? null;
    const asked = () =>
      (core.commands("finder_query").at(-1)?.args.request as { keys: string[] })
        .keys;
    await settled(() => expect(pills(host)).toHaveLength(3));
    await key("ArrowLeft");
    await key("ArrowLeft");
    expect(focused()).toContain("level");
    await key("Backspace");
    await settled(() =>
      expect(asked()).toEqual(["room:W9", "kyomu:graduate_level:live-600"]),
    );
    expect(focused()).toContain("room:W9");
    // Left from the first pill leaves the search for the timetable side.
    await key("ArrowLeft");
    expect(focused()).toBeNull();
    expect(
      host.querySelector(".coursesLeft")?.contains(document.activeElement),
    ).toBe(true);
    // Right past the last pill comes back to the text.
    await act(async () => input.focus());
    await key("ArrowLeft");
    expect(focused()).toContain("level");
    await key("ArrowRight");
    expect(focused()).toBeNull();
    await key("Backspace");
    await settled(() => expect(asked()).toEqual(["room:W9"]));
  });

  it("commits at once, shows the condition until Core answers, and searches a composition only when it ends", async () => {
    let release!: () => void;
    const gate = new Promise<void>((resolve) => {
      release = resolve;
    });
    const options: FinderOptions = {
      courses: [eligible],
      suggestions: [{ kind: "text", key: "graph", count: -1 }],
    };
    const answer = finderHandler(options);
    app = await mountPlanner({
      handle: (command, args, core) =>
        command === "finder_query" &&
        (args.request as { action?: FinderAction }).action?.kind === "commit"
          ? gate.then(() => answer(command, args, core))
          : answer(command, args, core),
    });
    const { host, core } = app;
    const input = await enablePlanning(app);
    await typeInto(input, "graph");
    await settled(() =>
      expect(host.querySelectorAll('[role="option"]')).toHaveLength(1),
    );
    await act(async () => {
      input.dispatchEvent(
        new KeyboardEvent("keydown", { key: "Enter", bubbles: true }),
      );
    });
    // Before Core answers: the field is empty, the list is closed and the
    // condition waits as a pill.
    expect(input.value).toBe("");
    expect(host.querySelectorAll('[role="option"]')).toHaveLength(0);
    expect(host.querySelector(".finderPill.pending")?.textContent).toBe(
      "graph",
    );
    await act(async () => {
      release();
      await gate;
    });
    await settled(() => expect(pills(host)).toEqual(["Timegraph"]));
    expect(host.querySelector(".finderPill.pending")).toBeNull();

    // An IME composition is shown but not searched until it ends; the input
    // event a webview sends after the end does not search it again.
    const searches = () => core.commands("finder_query").length;
    const before = searches();
    await act(async () => {
      input.dispatchEvent(
        new CompositionEvent("compositionstart", { bubbles: true }),
      );
    });
    await typeInto(input, "ぶつ");
    await typeInto(input, "物理");
    expect(searches()).toBe(before);
    await act(async () => {
      input.dispatchEvent(
        new CompositionEvent("compositionend", { bubbles: true, data: "物理" }),
      );
    });
    await settled(() =>
      expect(core.commands("finder_query").at(-1)?.args.request).toMatchObject({
        input: "物理",
        keys: ["graph"],
      }),
    );
    expect(searches()).toBe(before + 1);
    await typeInto(input, "物理");
    expect(searches()).toBe(before + 1);
  }, 60_000);

  it("searches only the stored catalog and renders a large result in batches of mounted rows", async () => {
    const courses = Array.from({ length: 1000 }, (_, index) =>
      offering(
        String(202600000 + index),
        `CSC.T${index}`,
        `Official course ${index}`,
      ),
    );
    app = await mountPlanner({
      handle: finderHandler({ courses }),
    });
    const searchInput = await enablePlanning(app, false);
    expect(app.host.querySelectorAll(".finderRow")).toHaveLength(0);
    expect(app.core.commands("finder_query")).toHaveLength(0);
    await act(async () => searchInput.focus());
    // The whole stored result is counted at once; rows mount in batches.
    await settled(() =>
      expect(app!.host.textContent).toContain("Courses: 1000"),
    );
    while (buttonByText(app.host, "Load more courses")) {
      await click(buttonByText(app.host, "Load more courses")!);
      expect(app.host.querySelectorAll(".finderRow").length).toBeLessThan(25);
    }
    expect(app.host.textContent).toContain("Official course 0");
    expect(app.host.textContent).not.toContain("Official course 999");
    const scroll = app.host.querySelector<HTMLElement>(".finderResults")!;
    await act(async () => {
      scroll.scrollTo({ top: 999 * 96 });
    });
    await settled(() =>
      expect(app!.host.textContent).toContain("Official course 999"),
    );
    expect(app.host.querySelectorAll(".finderRow").length).toBeLessThan(25);
    expect(app.host.textContent).not.toContain("Load more courses");
    // Every search is the local finder query; nothing asks 教務Web.
    expect(
      app.core.calls.some((call) =>
        ["catalog_query", "cancel_pull"].includes(call.command),
      ),
    ).toBe(false);
    const queriesBeforeNavigation = app.core.commands("finder_query").length;
    await click(buttonByText(app.host, "Today")!);
    await click(buttonByText(app.host, "Timetable")!);
    await required(
      () => app!.host.querySelector("#course-finder-input"),
      "fresh search panel",
    );
    expect(app.host.querySelectorAll(".finderRow")).toHaveLength(0);
    expect(app.core.commands("finder_query")).toHaveLength(
      queriesBeforeNavigation,
    );
  });

  it("says the year's catalog is downloading while nothing is stored and shows each department as Core commits it", async () => {
    let stored: FinderCourse[] = [];
    let catalogYears: FinderPage["catalogYears"] | undefined;
    app = await mountPlanner({
      handle: (command, args, core) =>
        command === "finder_query"
          ? finderPage(
              { courses: stored, catalogYears },
              args.request as Record<string, unknown>,
              core,
            )
          : undefined,
    });
    const searchInput = await enablePlanning(app, false);
    await act(async () => searchInput.focus());
    const year = await settled(() => {
      const request = app!.core.commands("finder_query")[0]?.args.request as
        { year: number } | undefined;
      if (!request) throw new Error("the finder's first query is not ready");
      return request.year;
    });
    await settled(() =>
      expect(app!.core.calls.map((call) => call.args.hint)).toContainEqual({
        kind: "open",
        view: { kind: "finder", year },
      }),
    );
    const snapshot = (runs: unknown[]) =>
      act(async () =>
        app!.core.emit("sync-snapshot", {
          generation: runs.length + 1,
          resetting: false,
          attention: {
            primary: runs.length ? { kind: "active", run: "catalog" } : null,
            problem: null,
            busy: runs.length > 0,
          },
          runs,
          sources: [],
          references: [],
        }),
      );
    await snapshot([
      {
        run: "catalog",
        dataset: "reference",
        label: { key: "sync.dataset.reference", args: {} },
        priority: "visible",
        done: 3,
        total: 40,
        current: null,
        scope: String(year),
        held: null,
        failure: null,
      },
    ]);
    await settled(() =>
      expect(app!.host.querySelector(".courseFinder")!.textContent).toContain(
        `Downloading the ${year} course catalog`,
      ),
    );
    // Core commits the year's courses while the run goes on. Another year's
    // commit is not this finder's; the shown year's is queried at once.
    stored = [eligible];
    const queries = () => app!.core.commands("finder_query").length;
    const before = queries();
    await act(async () =>
      app!.core.emit("catalog-changed", { year: year + 1, version: 1 }),
    );
    expect(queries()).toBe(before);
    await act(async () =>
      app!.core.emit("catalog-changed", { year, version: 2 }),
    );
    await settled(() => {
      const finder = app!.host.querySelector(".courseFinder")!;
      expect(finder.textContent).not.toContain("Downloading");
      expect(finder.querySelectorAll(".finderRow")).toHaveLength(1);
      expect(finder.textContent).not.toContain("not published yet");
    });
    // Quarters served from the year before are named, and that year's
    // commits are followed too.
    catalogYears = [year, year, year - 1, year - 1];
    await act(async () =>
      app!.core.emit("catalog-changed", { year, version: 3 }),
    );
    await settled(() =>
      expect(app!.host.querySelector(".finderStatus")!.textContent).toContain(
        `The ${year} 3Q 4Q syllabus is not published yet. These are the ${year - 1} courses`,
      ),
    );
    const borrowed = queries();
    await act(async () =>
      app!.core.emit("catalog-changed", { year: year - 1, version: 4 }),
    );
    await settled(() => expect(queries()).toBeGreaterThan(borrowed));
  });

  it("shows course search results on the right and places an eligible course when its row Add is clicked", async () => {
    app = await mountPlanner({
      handle: finderHandler({
        courses: [eligible],
        recommended: { [eligible.code]: { group: "B", mark: "recommended" } },
      }),
      apply: (intent, core) => {
        // Core reads each added class from the stored syllabus by its id.
        if (intent.kind === "editPlan" && intent.edit.kind === "add") {
          const rows = intent.edit.offerings
            .filter(({ id }) => id === eligible.id)
            .map(() => courseFor(eligible));
          core.publish(
            workspaceFixture({
              courses: rows,
              planItems: rows.map((course) => planItemFor(course)),
            }),
          );
        }
      },
    });
    const { host, core } = app;
    const input = await enablePlanning(app);
    await typeInto(input, "graph");

    // The search and its results sit on the right of the timetable.
    const side = await required(
      () => host.querySelector(".coursesSide .courseFinder"),
      "the search panel",
    );
    await settled(() => expect(side.textContent).toContain("Graph Algorithms"));
    // The mark Core found in the study guide: ◎ required, ○ recommended.
    expect(side.querySelector(".finderBadges")?.textContent).toBe("B ○");
    expect(host.querySelector(".coursesLeft .ttCard")).not.toBeNull();
    // The panel is the whole search: no separate search field or add button.
    expect(side.querySelector('input[type="search"]')).toBeNull();
    expect(side.textContent).not.toMatch(/＋ Course|Filters/);

    const add = await required(
      () =>
        [...host.querySelectorAll<HTMLButtonElement>(".finderAdd")].find(
          (button) => button.textContent === "Add",
        ),
      "the row Add action",
    );
    await click(add);

    await settled(() =>
      expect(timetableTitles(host)).toEqual(["Graph Algorithms"]),
    );
    const intent = recordedEdit(core, "add");
    expect(intent.termId).toBe("2026-3Q");
    expect(intent.offerings).toEqual([{ id: eligible.id }]);
    await settled(() =>
      expect(host.querySelector(".finderRow")?.textContent).toContain("Added"),
    );
    // The notice says what went where, so a course added by mistake can be
    // found: the year, its quarters and its times.
    await settled(() =>
      expect(document.body.textContent).toContain(
        "Added Graph Algorithms · 2026 3Q 火7-8",
      ),
    );

    // Undo steps back through the plan's edits, from the toolbar or the
    // platform's keys; a text field keeps the keys for its own text.
    const steps = () =>
      core.intents.filter((intent) => intent.kind === "undoPlanEdit");
    const pressUndo = (target: Element) =>
      act(async () => {
        target.dispatchEvent(
          new KeyboardEvent("keydown", {
            key: "z",
            metaKey: true,
            bubbles: true,
          }),
        );
      });
    await pressUndo(input);
    expect(steps()).toEqual([]);
    await click(
      await required(
        () => host.querySelector<HTMLButtonElement>('[aria-label="Undo"]'),
        "the toolbar's Undo",
      ),
    );
    await pressUndo(document.body);
    await settled(() =>
      expect(steps()).toEqual([
        { kind: "undoPlanEdit", step: null },
        { kind: "undoPlanEdit", step: null },
      ]),
    );
  }, 60_000);

  it("offers no Undo for an add that Core recorded no step for", async () => {
    app = await mountPlanner({
      // Core numbers a step only for an edit that changed rows; an add of a
      // course already there records none, and an Undo offered for it would
      // take back the unrelated edit before it.
      handle: finderHandler({ courses: [eligible] }, (command, _args, core) =>
        command === "commit"
          ? {
              ...core.commit(),
              planHistory: { undo: 7, redo: null },
              planStep: null,
            }
          : undefined,
      ),
    });
    const { host, core } = app;
    const input = await enablePlanning(app);
    await typeInto(input, "graph");
    await click(
      await required(
        () => host.querySelector<HTMLButtonElement>(".finderAdd"),
        "the row Add action",
      ),
    );
    await settled(() =>
      expect(host.querySelector(".finderRow .finderPlaced")?.textContent).toBe(
        "Added",
      ),
    );
    expect(document.body.textContent).not.toContain("Added Graph Algorithms ·");
    expect(buttonByText(document.body, "Undo")).toBeUndefined();
    expect(
      core.intents.filter((intent) => intent.kind === "undoPlanEdit"),
    ).toEqual([]);
  }, 60_000);

  it("shows an added course as saving until Core commits it", async () => {
    let release!: () => void;
    const gate = new Promise<void>((resolve) => {
      release = resolve;
    });
    app = await mountPlanner({
      handle: finderHandler({ courses: [eligible] }, (command, _args, core) =>
        command === "commit"
          ? gate.then(() => {
              const rows = [eligibleCourse];
              core.publish(
                workspaceFixture({
                  courses: rows,
                  planItems: rows.map((course) => planItemFor(course)),
                }),
              );
              return core.commit();
            })
          : undefined,
      ),
    });
    const { host } = app;
    const input = await enablePlanning(app);
    await typeInto(input, "graph");
    await click(
      await required(
        () => host.querySelector<HTMLButtonElement>(".finderAdd"),
        "the row Add action",
      ),
    );
    expect(host.querySelector(".finderRow .finderPlaced")?.textContent).toBe(
      "Added · saving",
    );
    await act(async () => {
      release();
      await gate;
    });
    await settled(() =>
      expect(host.querySelector(".finderRow .finderPlaced")?.textContent).toBe(
        "Added",
      ),
    );
    await settled(() =>
      expect(timetableTitles(host)).toEqual(["Graph Algorithms"]),
    );
  }, 60_000);

  it("replaces the time condition on a plain slot click and appends with the meta key", async () => {
    let release!: () => void;
    const held = new Promise<void>((resolve) => {
      release = resolve;
    });
    const answer = finderHandler({ courses: [eligible] });
    app = await mountPlanner({
      handle: (command, args, core) =>
        command === "finder_query" &&
        (args.request as { action?: FinderAction }).action?.kind ===
          "toggleTime"
          ? held.then(() => answer(command, args, core))
          : answer(command, args, core),
    });
    const { host } = app;
    await enablePlanning(app);

    // Weekdays only until the weekend is asked for, and Sunday never has a
    // pickable slot because classes run Monday to Saturday.
    expect(host.querySelectorAll(".ttCol")).toHaveLength(5);
    await click(
      await required(
        () => host.querySelector(".weekLength"),
        "the week-length toggle",
      ),
    );
    const columns = host.querySelectorAll(".ttCol");
    expect(columns).toHaveLength(7);
    expect(columns[6].querySelector(".ttSlot")).toBeNull();
    expect(columns[5].querySelector(".ttSlot")).not.toBeNull();

    // A plain slot click replaces the time condition; ⌘/Ctrl appends one.
    // The slot lights up before Core answers.
    const slot = (column: number) =>
      host.querySelectorAll(".ttCol")[column].querySelector(".ttSlot");
    await clickSlot(app, 1, false);
    expect(slot(1)?.getAttribute("aria-pressed")).toBe("true");
    expect(pills(host)).toEqual([]);
    await act(async () => {
      release();
      await held;
    });
    await settled(() => expect(pills(host)).toEqual(["Time火1-2"]));
    expect(slot(1)?.getAttribute("aria-pressed")).toBe("true");

    await clickSlot(app, 0, true);
    await settled(() =>
      expect(pills(host)).toEqual(["Time火1-2", "Time月1-2"]),
    );
  }, 60_000);

  it("opens a search result's details over the timetable", async () => {
    app = await mountPlanner();
    const { host } = app;
    const input = await enablePlanning(app);
    await typeInto(input, "graph");

    const row = await required(
      () => host.querySelector<HTMLButtonElement>(".finderMain"),
      "the search result row",
    );
    await click(row);

    const panel = await required(
      () => host.querySelector(".coursesLeft .coursesSidePanel .coursePanel"),
      "the result details panel",
    );
    expect(panel.textContent).toContain("Graph Algorithms");
    // The school's syllabus page is shown inside the panel.
    expect(
      panel.querySelector('iframe[title="Official syllabus"]'),
    ).not.toBeNull();
    // It covers the timetable rather than replacing it.
    expect(host.querySelector(".coursesLeft .ttCard")).not.toBeNull();
  }, 60_000);

  it("walks the results with the arrow keys and acts on a cell with Enter", async () => {
    const second = offering("202602422", "CSC.T253", "Graph Theory");
    app = await mountPlanner({
      handle: finderHandler({ courses: [eligible, second] }),
    });
    const { host, core } = app;
    const input = await enablePlanning(app);
    await settled(() =>
      expect(host.querySelectorAll(".finderRow")).toHaveLength(2),
    );
    const key = (value: string) =>
      act(async () => {
        input.dispatchEvent(
          new KeyboardEvent("keydown", { key: value, bubbles: true }),
        );
      });
    // The course the keys are on and its cell: 0 tick, 1 course, 2 Add.
    const at = () => {
      const cell = host.querySelector<HTMLElement>(".finderRow [data-cursor]");
      if (!cell) return null;
      const title = cell.closest(".finderRow")?.querySelector(".finderMain b");
      const column = cell.id.endsWith("-add")
        ? 2
        : cell.id.endsWith("-open")
          ? 1
          : 0;
      return [title?.textContent, column];
    };

    // Enter on an empty box comes down to the first course's Add; Up and
    // Down move between courses, Left and Right between its cells.
    await key("Enter");
    expect(at()).toEqual(["Graph Algorithms", 2]);
    await key("ArrowDown");
    await key("ArrowDown");
    expect(at()).toEqual(["Graph Theory", 2]);
    await key("ArrowLeft");
    await key("ArrowLeft");
    expect(at()).toEqual(["Graph Theory", 0]);
    // Enter does what a click on the cell does: tick, open, add.
    await key("Enter");
    expect(
      host.querySelector(`#finder-${second.id}`)?.getAttribute("data-state"),
    ).toBe("checked");
    await key("ArrowRight");
    await key("Enter");
    const panel = await required(
      () => host.querySelector(".coursesLeft .coursesSidePanel .coursePanel"),
      "the result details panel",
    );
    expect(panel.textContent).toContain("Graph Theory");
    expect(at()).toEqual(["Graph Theory", 1]);
    await key("ArrowUp");
    await key("ArrowRight");
    await key("Enter");
    await settled(() =>
      expect(recordedEdit(core, "add").offerings.map((row) => row.id)).toEqual([
        eligible.id,
      ]),
    );

    // Up from the first course goes back to the box, and so does Tab.
    await settled(() => expect(at()?.[1]).toBe(2));
    while (at()) await key("ArrowUp");
    expect(at()).toBeNull();
    await key("Enter");
    expect(at()).not.toBeNull();
    await key("Tab");
    expect(at()).toBeNull();
  }, 60_000);

  it("moves the keys between the timetable side and the search with Left and Right", async () => {
    app = await mountPlanner({
      handle: finderHandler({ courses: [eligible] }),
    });
    const { host } = app;
    const input = await enablePlanning(app);
    await settled(() =>
      expect(host.querySelectorAll(".finderRow")).toHaveLength(1),
    );
    // The keys go where the focus is, as a person's do.
    const press = (value: string) =>
      act(async () => {
        (document.activeElement ?? document.body).dispatchEvent(
          new KeyboardEvent("keydown", { key: value, bubbles: true }),
        );
      });
    const cell = () =>
      host.querySelector<HTMLElement>(".finderRow [data-cursor]")?.id;
    const tick = `finder-${eligible.id}`;

    // A course's details opened from the list keep the keys in the list;
    // Left from its tick goes to the details over the timetable, and Right
    // comes back to the same cell.
    await press("Enter");
    await press("ArrowLeft");
    await press("Enter");
    const over = await required(
      () => host.querySelector<HTMLElement>(".coursesLeft > .coursesSidePanel"),
      "the result details panel",
    );
    expect(cell()).toBe(`${tick}-open`);
    await press("ArrowLeft");
    await press("ArrowLeft");
    expect(document.activeElement).toBe(over);
    await press("ArrowRight");
    expect(document.activeElement).toBe(input);
    expect(cell()).toBe(tick);

    // After a time slot is picked, Right goes from it to the search box, and
    // Left from the box's left edge comes back to it.
    await click(
      await required(
        () =>
          host.querySelector<HTMLButtonElement>(
            ".coursesLeft .coursePanel header button",
          ),
        "the details panel's Close",
      ),
    );
    const slot = host.querySelector<HTMLButtonElement>(".ttCol .ttSlot")!;
    await act(async () => slot.focus());
    await clickSlot(app, 0, false);
    await press("ArrowRight");
    expect(document.activeElement).toBe(input);
    for (let i = 0; i < 10 && document.activeElement === input; i += 1)
      await press("ArrowLeft");
    expect(document.activeElement).toBe(slot);
  }, 60_000);

  it("opens a placed course's details over the search panel", async () => {
    const course = courseFor(eligible, {
      meetings: eligibleCourse.meetings.map((meeting) => ({
        ...meeting,
        room: "W9-323",
      })),
    });
    app = await mountPlanner({
      workspace: workspaceFixture({
        courses: [course],
        planItems: [planItemFor(course)],
      }),
    });
    const { host } = app;
    await enablePlanning(app);

    const block = await required(
      () => host.querySelector<HTMLButtonElement>(".ttBlock.course"),
      "the placed course block",
    );
    expect(block.title).toContain("W9-323");
    expect(block.title).toContain("15:25–17:05");
    await click(block);

    const panel = await required(
      () => host.querySelector(".coursesSide .coursesSidePanel .coursePanel"),
      "the course details panel",
    );
    expect(panel.textContent).toContain("Graph Algorithms");
    // Planning only: materials and assignments are read in Lectures.
    expect(panel.querySelector('[role="tab"]')).toBeNull();
    // The search stays behind the panel, and a click on a block never removes it.
    expect(host.querySelector(".coursesSide .courseFinder")).not.toBeNull();
    expect(host.querySelector(".ttBlock.course")).not.toBeNull();

    const toLectures = buttonByText(panel, "Open in Lectures");
    if (!toLectures) throw new Error("the Open in Lectures action is missing");
    await click(toLectures);
    await until(() =>
      expect(window.location.hash).toBe(`#${paths.lectures(course.id)}`),
    );
  }, 60_000);
});

/* ------------------------------------------------------------------ *
 * Eligibility.
 * ------------------------------------------------------------------ */

describe("course eligibility", () => {
  it("ticks one class of a course, keeps the choice when the add fails and drops it once another class is added", async () => {
    // Another class of the same course, as Core names its subject.
    const otherClass = { ...eligible, id: "202602422" };
    const another = offering("202602500", "CSC.T300", "Another Course");
    let sent: unknown;
    let fail = true;
    app = await mountPlanner({
      handle: finderHandler(
        {
          courses: [eligible, otherClass],
          byInput: { other: [otherClass, another] },
        },
        (command, args) => {
          if (command === "commit") {
            const intent = args.intent as WorkspaceIntent;
            if (intent.kind === "editPlan" && intent.edit.kind === "add") {
              sent = intent.edit.offerings;
              if (fail) {
                fail = false;
                throw new Error("write failed");
              }
            }
          }
          return undefined;
        },
      ),
    });
    const { host } = app;
    const input = await enablePlanning(app);
    await typeInto(input, "graph");

    // Ticking the other class of a course takes it in place of the first.
    const other = await required(
      () => host.querySelector<HTMLButtonElement>(`#finder-${otherClass.id}`),
      "the other class's checkbox",
    );
    await click(other);
    const selected = host.querySelector<HTMLButtonElement>(
      `#finder-${eligible.id}`,
    )!;
    await click(selected);
    expect(other.getAttribute("aria-checked")).toBe("false");
    expect(host.querySelector(".finderFoot")?.textContent).toContain(
      "1 selected · 2",
    );
    const addSelected = await required(
      () => host.querySelector<HTMLButtonElement>(".finderFoot .primary"),
      "the footer Add",
    );
    await click(addSelected);

    await settled(() =>
      expect(host.querySelector(".finderError")?.textContent).toContain(
        "write failed",
      ),
    );
    expect(sent).toEqual([{ id: eligible.id }]);
    // The row is offered again and the choice survives, so it can be retried.
    expect(host.querySelector(".finderRow .finderAdd")?.textContent).toBe(
      "Add",
    );
    expect(selected.getAttribute("aria-checked")).toBe("true");
    expect(host.querySelector(".finderFoot")?.textContent).toContain(
      "1 selected",
    );
    // Nothing was committed, so there is nothing to undo.
    expect(buttonByText(host, "Undo")).toBeUndefined();
    expect(
      host.querySelector<HTMLButtonElement>(".finderFoot .primary")?.disabled,
    ).toBe(false);

    // Out of the results, the ticked class still leaves the ticks once
    // another class of its course is added; another course's tick stays.
    await typeInto(input, "other");
    await click(
      await required(
        () => host.querySelector<HTMLButtonElement>(`#finder-${another.id}`),
        "another course's checkbox",
      ),
    );
    expect(host.querySelector(`#finder-${eligible.id}`)).toBeNull();
    await click(
      host.querySelector<HTMLButtonElement>(`#finder-${otherClass.id}-add`)!,
    );
    await settled(() => expect(sent).toEqual([{ id: otherClass.id }]));
    await settled(() =>
      expect(host.querySelector(".finderFoot")?.textContent).toContain(
        "1 selected",
      ),
    );
    await click(host.querySelector<HTMLButtonElement>(".finderFoot .primary")!);
    await settled(() => expect(sent).toEqual([{ id: another.id }]));
  }, 60_000);

  it("shows a first-year upper-level course but disables every way of adding it", async () => {
    const eligibility = {
      [eligible.id]: {
        status: "ineligible",
        reason: "undergraduateFirstYearUpperLevel",
      },
    };
    const options: FinderOptions = {
      courses: [eligible],
      widened: [hidden],
      eligibility,
    };
    app = await mountPlanner({
      handle: finderHandler(options),
      apply: applySettings,
    });
    const { host, core } = app;
    const input = await enablePlanning(app);
    await typeInto(input, "graph");

    const checkbox = await required(
      () => host.querySelector<HTMLButtonElement>(`#finder-${eligible.id}`),
      "the row checkbox",
    );
    const add = await required(
      () => host.querySelector<HTMLButtonElement>(".finderAdd"),
      "the row Add action",
    );
    expect(checkbox.disabled).toBe(true);
    expect(add.disabled).toBe(true);
    expect(host.textContent).toContain(
      "Not available to regular first-year undergraduate students",
    );
    expect(
      host.querySelector<HTMLButtonElement>(".finderFoot .primary")?.disabled,
    ).toBe(true);

    // Asking for unavailable courses widens the query — a course Core would
    // otherwise leave out appears — but adds nothing to the timetable.
    const show = await required(
      () => buttonByText(host, "Show unavailable courses"),
      "the Show unavailable button",
    );
    await click(show);
    await settled(() =>
      expect(buttonByText(host, "Hide unavailable courses")).toBeDefined(),
    );
    await settled(() => expect(host.textContent).toContain("Only When Shown"));
    expect(add.disabled).toBe(true);

    // The level buttons start with both on (every level). Clicking 400–600
    // keeps 100–300 alone, at once; this device stores it, and Core's next
    // page reads it. The last one on cannot be turned off.
    const level = (label: string) =>
      [
        ...host.querySelectorAll<HTMLButtonElement>(".finderLevels button"),
      ].find((button) => button.textContent === label)!;
    expect(level("100–300").dataset.state).toBe("on");
    expect(level("400–600").dataset.state).toBe("on");
    await click(level("400–600"));
    expect(level("400–600").dataset.state).toBe("off");
    await settled(() =>
      expect(core.workspace.settings.finderLevels).toBe("lower"),
    );
    await settled(() =>
      expect(core.commands("finder_query").at(-1)!.args.request).toMatchObject({
        input: "graph",
      }),
    );
    await click(level("100–300"));
    expect(level("100–300").dataset.state).toBe("on");
    // Both on again is every level, which clears the setting.
    await click(level("400–600"));
    await settled(() =>
      expect(core.workspace.settings.finderLevels).toBeUndefined(),
    );
    expect(level("100–300").dataset.state).toBe("on");
    expect(level("400–600").dataset.state).toBe("on");

    // Its syllabus panel's Add follows the list, with the same reason, as
    // the course stands now: open, then awaiting its grade, then passed.
    await click(
      host.querySelector<HTMLButtonElement>(`#finder-${eligible.id}-open`)!,
    );
    const panel = await required(
      () => host.querySelector<HTMLElement>(".coursePanel"),
      "the course's syllabus panel",
    );
    const panelAdd = () => buttonByText(panel, "Add")!;
    const note = () => panel.querySelector(".coursePanelNote")?.textContent;
    await settled(() =>
      expect(note()).toContain("Not available to regular first-year"),
    );
    expect(panelAdd().disabled).toBe(true);
    options.eligibility = {};
    const reasons: Record<string, string | null | undefined> = {};
    for (const standing of ["open", "awaiting", "passed"] as const) {
      options.standings = { [eligible.id]: standing };
      await typeInto(input, `graph ${standing}`);
      await settled(() =>
        expect(panelAdd().disabled).toBe(standing !== "open"),
      );
      if (standing === "open") continue;
      reasons[standing] = note();
      expect(reasons[standing]).toBe(
        host.querySelector(`.finderRow .finderBadges .clash`)?.textContent,
      );
    }
    await click(panelAdd());
    expect(planEdits(core, "add")).toEqual([]);
    // A search that leaves it out does not open it again: Core answers the
    // class open in the panel with every page, passed and then awaiting its
    // grade, and once a grade lets it be taken again it is added.
    const other = offering("202602422", "CSC.T253", "Graph Theory");
    options.byInput = { theory: [other], theorem: [other], theories: [other] };
    for (const [search, standing] of [
      ["theory", "passed"],
      ["theorem", "awaiting"],
    ] as const) {
      options.standings = { [eligible.id]: standing };
      await typeInto(input, search);
      await settled(() => expect(note()).toBe(reasons[standing]));
      expect(host.querySelector(`#finder-${eligible.id}`)).toBeNull();
      expect(panelAdd().disabled).toBe(true);
      await click(panelAdd());
      expect(planEdits(core, "add")).toEqual([]);
    }
    options.standings = {};
    await typeInto(input, "theories");
    await settled(() => expect(panelAdd().disabled).toBe(false));
    await click(panelAdd());
    await settled(() =>
      expect(recordedEdit(core, "add")).toMatchObject({
        offerings: [{ id: eligible.id }],
      }),
    );
  }, 60_000);

  it("keeps an unknown approval rule actionable and says what must be confirmed", async () => {
    const eligibility = {
      [eligible.id]: {
        status: "unknown",
        reason: "graduateCourseApprovalRequired",
      },
    };
    app = await mountPlanner({
      handle: finderHandler({ courses: [eligible], eligibility }),
    });
    const { host } = app;
    const input = await enablePlanning(app);
    await typeInto(input, "graph");

    const add = await required(
      () => host.querySelector<HTMLButtonElement>(".finderAdd"),
      "the row Add action",
    );
    expect(add.disabled).toBe(false);
    await settled(() =>
      expect(host.textContent).toContain(
        "Course approval after the research proposal presentation must be confirmed",
      ),
    );
  }, 60_000);
});

/* ------------------------------------------------------------------ *
 * Clashes.
 * ------------------------------------------------------------------ */

describe("a clashing course", () => {
  it("writes a course's note from its right-click menu and shows it under the room", async () => {
    const course = {
      ...eligibleCourse,
      meetings: eligibleCourse.meetings.map((meeting) => ({
        ...meeting,
        room: "W9-324",
      })),
    };
    app = await mountPlanner({
      workspace: workspaceFixture({
        courses: [course],
        planItems: [planItemFor(course)],
      }),
      handle: finderHandler({ courses: [eligible] }),
      queries: {
        ...plannerQueries([FALLBACK]),
        planningWeek: (_query: unknown, core: FakeCore) =>
          planningWeekFor(core.workspace),
      },
      apply: (intent, core) => {
        if (intent.kind === "setTimetableNote")
          core.publish({
            ...core.workspace,
            courses: core.workspace.courses.map((row) => ({
              ...row,
              overrides: { ...row.overrides, note: intent.note as string },
            })),
          });
      },
    });
    const { host, core } = app;
    const block = await required(
      () => host.querySelector<HTMLElement>(".ttBlock.course"),
      "the course on the timetable",
    );
    await act(async () => {
      block.dispatchEvent(
        new MouseEvent("contextmenu", { bubbles: true, cancelable: true }),
      );
    });
    const entry = await required(
      () => menuItems().find((item) => item.textContent?.includes("Add note")),
      "the menu's note entry",
    );
    // The school's course is not the person's to delete.
    expect(menuItems().map((item) => item.textContent)).not.toContain("Delete");
    await click(entry);
    const dialog = await required(
      () => document.querySelector<HTMLElement>('[role="dialog"]'),
      "the note form",
    );
    // The closing menu holds focus while the form opens; typing goes to the
    // field all the same.
    await settled(() =>
      expect(document.activeElement).toBe(dialog.querySelector("input")),
    );
    await typeInto(dialog.querySelector("input")!, "Bring the laptop");
    await click(buttonByText(dialog, "Save")!);
    await settled(() =>
      expect(
        host.querySelector(".ttBlock .ttRoom")?.nextElementSibling?.textContent,
      ).toBe("Bring the laptop"),
    );
    expect(recordedIntent(core, "setTimetableNote")).toMatchObject({
      courseId: course.id,
      note: "Bring the laptop",
    });
  }, 60_000);

  it("names a draft's kind in its right-click menu, changes it and removes the draft", async () => {
    const course = courseFor(eligible);
    // Another class of the course, chosen: choosing this one sets it aside.
    const chosen = courseFor(
      offering("202602422", "CSC.T252", "Graph Algorithms, Other Class"),
    );
    // The year's plan: unreadable at first, then held until released, and
    // naming what choosing this one sets aside.
    let unreadable = true;
    let held: Promise<void> | undefined;
    let aside: string[] = [];
    app = await mountPlanner({
      workspace: workspaceFixture({
        courses: [course, chosen],
        planItems: [planItemFor(course), planItemFor(chosen)],
      }),
      handle: finderHandler({ courses: [eligible] }, (command, _args, core) => {
        if (command !== "year_plan") return undefined;
        const answer = {
          quarters: [],
          attending: 0,
          unpaired: [],
          years: [],
          trials: {},
          setsAside: aside.length ? { [course.id]: aside } : {},
          unreadable: [],
          reads: FINDER_READS,
          seq: core.seq,
        };
        return Promise.resolve(held).then(() => {
          if (unreadable) throw new Error("the plan rows are locked");
          return answer;
        });
      }),
      // Core's placement actions for a draft kept as a candidate.
      queries: plannerQueries([FALLBACK], {
        [course.id]: {
          planState: "candidate",
          owned: false,
          timetable: null,
        },
      }),
    });
    const { host, core } = app;
    const block = await required(
      () =>
        [...host.querySelectorAll<HTMLElement>(".ttBlock.course")].find(
          (node) =>
            node.textContent?.includes(`${course.title}`) &&
            !node.textContent.includes("Other Class"),
        ),
      "the draft on the timetable",
    );
    const menu = async () => {
      await act(async () => {
        block.dispatchEvent(
          new MouseEvent("contextmenu", { bubbles: true, cancelable: true }),
        );
      });
      return required(() => {
        const items = menuItems();
        return items.length ? items : undefined;
      }, "the draft's menu");
    };
    // Under the course's heading, the timetable's names; only the kind it is
    // now is checked, and Delete stands apart.
    const items = await menu();
    expect(items.map((item) => item.textContent)).toEqual([
      "Add note",
      "Chosen",
      "Candidate",
      "Attending",
      "Delete",
    ]);
    expect(
      document.querySelector('[role="menu"] .uiMenuLabel')?.textContent,
    ).toBe("This course");
    expect(items.map((item) => Boolean(item.querySelector("svg")))).toEqual([
      true,
      false,
      true,
      false,
      true,
    ]);
    // Choosing waits for the year's plan, which names what it sets aside:
    // not while it cannot be read (the notice says why and retries), nor
    // while it loads, from the menu or the course's panel.
    const chosenItem = () =>
      menuItems().find((item) => item.textContent === "Chosen")!;
    await settled(() =>
      expect(document.body.textContent).toContain("the plan rows are locked"),
    );
    expect(chosenItem().hasAttribute("data-disabled")).toBe(true);
    await click(chosenItem());
    await act(async () => {
      document.dispatchEvent(
        new KeyboardEvent("keydown", { key: "Escape", bubbles: true }),
      );
    });
    await click(block);
    const panelChosen = () =>
      buttonByText(
        document.querySelector<HTMLElement>(".coursePanel")!,
        "Chosen",
      )!;
    await settled(() => expect(panelChosen().disabled).toBe(true));
    let release = () => {};
    held = new Promise((resolve) => (release = resolve));
    unreadable = false;
    await click(buttonByText(document.body, "Retry")!);
    expect(panelChosen().disabled).toBe(true);
    expect(planEdits(core, "mark")).toEqual([]);
    held = undefined;
    await act(async () => release());
    // Read, with no other class chosen, it is chosen at once; the next read
    // names the class chosen beside it.
    await settled(() => expect(panelChosen().disabled).toBe(false));
    aside = [chosen.id];
    await click(panelChosen());
    await settled(() =>
      expect(recordedEdit(core, "mark")).toMatchObject({
        courseId: course.id,
        state: "planned",
        setsAside: [],
      }),
    );
    expect(document.querySelector('[role="dialog"]')).toBeNull();
    // Choosing it keeps the class chosen beside it as a candidate, once the
    // person says so; Cancel changes nothing.
    const choose = async () => {
      await click(
        (await menu()).find((item) => item.textContent === "Chosen")!,
      );
      return required(
        () => document.querySelector<HTMLElement>('[role="dialog"]'),
        "the confirmation",
      );
    };
    const dialog = await choose();
    expect(dialog.textContent).toContain(
      `Choosing ${course.title} keeps ${chosen.title}, another class of the same course, as a candidate.`,
    );
    await click(buttonByText(dialog, "Cancel")!);
    expect(planEdits(core, "mark")).toHaveLength(1);
    // What it sets aside changes while the person is asked: they are asked
    // again about what it sets aside now, and nothing is sent until then.
    const asked = await choose();
    held = new Promise((resolve) => (release = resolve));
    aside = [chosen.id, "202602499"];
    await act(async () => {
      core.emit("workspace-changed", {
        seq: core.commit().seq,
        source: "school-pull",
        changes: [...FINDER_READS],
      });
    });
    await settled(() => expect(panelChosen().disabled).toBe(true));
    held = undefined;
    await act(async () => release());
    await settled(() => expect(panelChosen().disabled).toBe(false));
    await click(buttonByText(asked, "Choose this class")!);
    const again = await required(
      () =>
        [...document.querySelectorAll<HTMLElement>('[role="dialog"]')].find(
          (node) => node.textContent?.includes("202602499"),
        ),
      "the confirmation, asked again",
    );
    expect(planEdits(core, "mark")).toHaveLength(1);
    await click(buttonByText(again, "Choose this class")!);
    await settled(() =>
      expect(planEdits(core, "mark").at(-1)).toMatchObject({
        courseId: course.id,
        state: "planned",
        setsAside: [chosen.id, "202602499"],
      }),
    );
    await click(
      (await menu()).find((item) => item.textContent === "Attending")!,
    );
    await settled(() =>
      expect(planEdits(core, "mark").at(-1)).toMatchObject({
        courseId: course.id,
        state: "attending",
      }),
    );
    // A draft leaves the plan at once: the notice offers its Undo.
    await click((await menu()).find((item) => item.textContent === "Delete")!);
    await settled(() =>
      expect(recordedEdit(core, "remove")).toMatchObject({
        courseIds: [course.id],
      }),
    );
    expect(document.querySelector('[role="dialog"]')).toBeNull();
  }, 60_000);

  it("deletes a course the person made from its right-click menu, once confirmed", async () => {
    const course = meetingCourse({
      periods: [1, 2],
      startTime: "08:50",
      endTime: "10:30",
    });
    app = await mountPlanner({
      workspace: workspaceFixture({
        courses: [course],
        planItems: [planItemFor(course)],
      }),
      // Core's placement actions for a course the person made.
      queries: plannerQueries([FALLBACK], {
        [course.id]: {
          owned: true,
          timetable: { kind: "manual", visible: true },
        },
      }),
    });
    const { host, core } = app;
    const block = await required(
      () => host.querySelector<HTMLElement>(".ttBlock.course"),
      "the course on the timetable",
    );
    const remove = async () => {
      await act(async () => {
        block.dispatchEvent(
          new MouseEvent("contextmenu", { bubbles: true, cancelable: true }),
        );
      });
      return required(
        () => menuItems().find((item) => item.textContent === "Delete"),
        "the menu's Delete",
      );
    };
    // Set apart in the danger colour; Cancel keeps the course.
    const entry = await remove();
    expect(entry.dataset.danger).toBe("true");
    await click(entry);
    await click(
      await required(
        () => buttonByText(document.body, "Cancel"),
        "the confirmation's Cancel",
      ),
    );
    expect(core.intents.map((intent) => intent.kind)).not.toContain(
      "deleteCourseBatch",
    );
    await click(await remove());
    await click(
      await required(
        () =>
          buttonByText(
            document.querySelector<HTMLElement>('[role="dialog"]')!,
            "Delete",
          ),
        "the confirmation's Delete",
      ),
    );
    await settled(() =>
      expect(recordedIntent(core, "deleteCourseBatch").courses).toEqual([
        { id: course.id, version: course.editVersion },
      ]),
    );
  }, 60_000);

  it("explains a placed clash where the course is clicked and offers every way out", async () => {
    const sectioned = { ...clashingCourse, code: "CSC.T999-02" };
    const workspace = workspaceFixture({
      courses: [eligibleCourse, sectioned],
      planItems: [planItemFor(eligibleCourse), planItemFor(sectioned)],
    });
    // Core names each side of the clash; the shell only renders it.
    const conflicts = [
      [eligibleCourse.id, sectioned.id, sectioned.title],
      [sectioned.id, eligibleCourse.id, eligibleCourse.title],
    ].map(([courseId, withCourseId, withTitle]) => ({
      courseId,
      day: 2,
      startTime: "10:45",
      endTime: "12:25",
      withCourseId,
      withTitle,
    }));
    const alternative = { ...clashing, id: "202600010", code: "CSC.T999-03" };
    const member = (course: typeof sectioned, draftTerm: string | null) => ({
      courseId: course.id,
      offeringId: course.offeringId,
      title: course.title,
      code: course.code,
      recommended: null,
      draftTerm,
    });
    app = await mountPlanner({
      workspace,
      handle: finderHandler({ courses: [eligible] }, (command, _args, core) =>
        command === "year_choices"
          ? {
              groups: [
                {
                  slots: [
                    {
                      termId: FALLBACK,
                      day: 2,
                      startTime: "10:45",
                      endTime: "12:25",
                    },
                  ],
                  members: [
                    member(eligibleCourse, null),
                    member(sectioned, FALLBACK),
                  ],
                  inseparable: [[eligibleCourse.id, sectioned.id]],
                },
              ],
              // A year on, it would meet an event of the person's own.
              moves: {
                [sectioned.id]: {
                  draftTerm: FALLBACK,
                  offeringId: sectioned.offeringId,
                  targets: [
                    {
                      termId: "2027-3Q",
                      clashes: [
                        { courseId: null, title: "Club", termId: null },
                      ],
                    },
                    { termId: "2028-3Q", clashes: [] },
                  ],
                  classes: [{ course: alternative, clashes: [], credits: 2 }],
                },
              },
              reads: FINDER_READS,
              seq: core.seq,
            }
          : command === "year_plan"
            ? {
                quarters: [],
                attending: 0,
                // A wellness practical alone in its year earns nothing.
                unpaired: [
                  {
                    courseId: "wellness",
                    title: "Wellness Exercise A2",
                    termId: "2026-1Q",
                  },
                ],
                years: [],
                trials: {},
                setsAside: {},
                unreadable: [],
                reads: FINDER_READS,
                seq: core.seq,
              }
            : undefined,
      ),
      queries: {
        // Only the other course is a draft the person can take off here.
        ...plannerQueries([FALLBACK], {
          [sectioned.id]: {
            planState: "planned",
            owned: false,
            timetable: null,
          },
        }),
        planningWeek: (_query: unknown, core: FakeCore) =>
          planningWeekFor(core.workspace, { conflictCount: 1, conflicts }),
      },
    });
    const { host, core } = app;
    // The toolbar says so while the plan stays that way.
    const unpaired = await required(
      () => host.querySelector<HTMLElement>(".academicQuarterLabel .uiTag"),
      "the unpaired practical",
    );
    expect(unpaired.textContent).toBe("PE class without a pair");
    expect(unpaired.title).toBe(
      "Wellness practicals this year: 1Q Wellness Exercise A2. An odd number, so one earns nothing.",
    );
    const panel = () => host.querySelector(".coursesSide .coursePanel");
    const notice = () => panel()?.querySelector(".coursePanelConflict");
    const button = (label: string) =>
      [...(notice()?.querySelectorAll("button") ?? [])].find(
        (node) => node.textContent?.trim() === label,
      );

    // The header count is a way in, not just a number.
    await click(
      await required(
        () => host.querySelector<HTMLButtonElement>(".conflictBadge"),
        "the conflict count",
      ),
    );
    // Every way out of the clash, and that no class avoids it.
    const list = await required(
      () => panel()?.querySelector<HTMLElement>(".clashGroup"),
      "the clash",
    );
    expect(list.textContent).toContain("Take them in different years.");
    expect(list.textContent).toContain("Already registered.");
    // The person picks the year; each says what it would clash with there.
    await click(buttonByText(list, "Move to another year")!);
    expect(menuItem("2027 3Q")?.textContent).toContain("Clashes with Club");
    await click(menuItem("2028 3Q · no conflict")!);
    await settled(() =>
      expect(recordedEdit(core, "replace")).toMatchObject({
        courseId: sectioned.id,
        termId: FALLBACK,
        offeringId: sectioned.offeringId,
        toTermId: "2028-3Q",
      }),
    );
    await click(buttonByText(list, eligibleCourse.title)!);
    await settled(() =>
      expect(panel()?.querySelector(".finderTitle b")?.textContent).toBe(
        "Graph Algorithms",
      ),
    );
    expect(notice()?.textContent).toContain("Clashing Lecture");
    expect(notice()?.textContent).toContain("10:45–12:25");

    await click(button("Remove")!);
    expect(recordedEdit(core, "remove")).toMatchObject({
      courseIds: [sectioned.id],
    });
    expect(panel()?.querySelector(".finderTitle b")?.textContent).toBe(
      "Graph Algorithms",
    );

    await click(button("Open")!);
    await settled(() =>
      expect(panel()?.querySelector(".finderTitle b")?.textContent).toBe(
        "Clashing Lecture",
      ),
    );
    expect(notice()?.textContent).toContain("Graph Algorithms");
    expect(button("Remove")).toBeUndefined();
    // The draft moves from its own panel too, not only from the clash list.
    const foot = await required(
      () => panel()?.querySelector<HTMLElement>(".coursePanelFoot"),
      "the panel's actions",
    );
    // Changing class and what the draft is (chosen, a candidate, attended)
    // sit in the same row.
    await click(
      await required(
        () => buttonByText(foot, "Change class"),
        "the class menu",
      ),
    );
    await click(menuItem(alternative.title)!);
    await settled(() => expect(planEdits(core, "replace")).toHaveLength(2));
    expect(planEdits(core, "replace")[1]).toMatchObject({
      courseId: sectioned.id,
      offeringId: alternative.id,
      toTermId: FALLBACK,
    });
    await click(buttonByText(foot, "Candidate")!);
    await settled(() =>
      expect(recordedEdit(core, "mark")).toMatchObject({
        courseId: sectioned.id,
        termId: FALLBACK,
        state: "candidate",
      }),
    );
    const moves = () => planEdits(core, "replace");
    await click(
      await required(
        () => buttonByText(foot, "Move to another year"),
        "the move menu",
      ),
    );
    await click(menuItem("2027 3Q")!);
    await settled(() => expect(moves()).toHaveLength(3));
    expect(moves()[2]).toMatchObject({
      courseId: sectioned.id,
      termId: FALLBACK,
      toTermId: "2027-3Q",
    });
    // The course left the quarter; the year's clashes it came from show again.
    await required(
      () => panel()?.querySelector<HTMLElement>(".clashGroup"),
      "the clash list",
    );
    await click(buttonByText(panel()!, eligibleCourse.title)!);
    await click(button("Open")!);

    await click(button("Find another class time")!);
    await settled(() => expect(panel()).toBeNull());
    // Every class group shares the code without its "-02" class suffix.
    await settled(() =>
      expect(core.commands("finder_query").at(-1)?.args.request).toMatchObject({
        keys: ["CSC.T999"],
      }),
    );
  }, 60_000);

  it("tags trial drafts, marks the ones to change and updates the matching ones", async () => {
    const workspace = workspaceFixture({
      courses: [eligibleCourse, clashingCourse],
      planItems: [
        planItemFor(eligibleCourse),
        planItemFor(clashingCourse, {
          id: "018f0000-0000-7000-8000-000000000003",
        }),
      ],
    });
    // Core checked both against the quarter's own syllabus: one class meets
    // as planned, the other has moved.
    const matched = { ...eligible, id: "202602521" };
    const moved = {
      ...clashing,
      id: "202600109",
      schedule: [{ kind: "weekly" as const, day: 4, periods: [5, 6] }],
    };
    const trial = (check: object, needsChange: boolean) => ({
      termId: FALLBACK,
      sourceYear: 2025,
      check,
      needsChange,
      fromEarlierYear: true,
    });
    const draft = { planState: "planned", owned: false, timetable: null };
    app = await mountPlanner({
      workspace,
      handle: finderHandler({ courses: [eligible] }, (command, _args, core) =>
        command === "year_plan"
          ? {
              quarters: [],
              attending: 0,
              unpaired: [],
              years: [],
              trials: {
                [eligibleCourse.id]: trial(
                  { kind: "matches", class: matched },
                  false,
                ),
                [clashingCourse.id]: trial(
                  { kind: "changed", class: moved },
                  true,
                ),
              },
              setsAside: {},
              unreadable: [],
              reads: FINDER_READS,
              seq: core.seq,
            }
          : command === "year_choices"
            ? { groups: [], moves: {}, reads: FINDER_READS, seq: core.seq }
            : undefined,
      ),
      queries: plannerQueries([FALLBACK], {
        [eligibleCourse.id]: draft,
        [clashingCourse.id]: draft,
      }),
    });
    const { host, core } = app;
    const block = (title: string) =>
      [...host.querySelectorAll<HTMLElement>(".ttBlock.course")].find((node) =>
        node.textContent?.includes(title),
      );
    // Both say they are trials; only the moved one is marked to change.
    const kept = await required(
      () => block(eligibleCourse.title),
      "the matching trial",
    );
    expect(kept.querySelector(".ttStateTag")?.textContent).toBe("Trial");
    expect(kept.classList.contains("trialMismatch")).toBe(false);
    const changed = block(clashingCourse.title)!;
    expect(changed.classList.contains("trialMismatch")).toBe(true);
    expect(changed.querySelector(".ttSourceChanged")?.textContent).toBe("!");
    expect(changed.title).toContain("The 2026 timetable moved this class");

    const notice = await required(
      () =>
        host.querySelector<HTMLElement>(".unifiedSchedule > .plannerNotice"),
      "the trial notice",
    );
    expect(notice.textContent).toContain("The 2026 timetable is out for 3Q");
    expect(notice.textContent).toContain(
      "Trial courses that match it: 1 · that need changing: 1",
    );
    expect(notice.textContent).toContain(
      "Only your own timetable changes; nothing is submitted to the school.",
    );
    await click(buttonByText(notice, "Update the matching trial courses (1)")!);
    await settled(() =>
      expect(recordedEdit(core, "adopt")).toEqual({
        kind: "adopt",
        termId: FALLBACK,
        drafts: [{ courseId: eligibleCourse.id, offeringId: matched.id }],
      }),
    );

    // The one to change says how, and takes the class's new time as the
    // person's own class change.
    await click(changed);
    const panelNotice = await required(
      () => host.querySelector<HTMLElement>(".coursePanel .plannerNotice"),
      "the course's trial notice",
    );
    expect(panelNotice.textContent).toContain("it needs changing");
    const useNew = [...panelNotice.querySelectorAll("button")].find((node) =>
      node.textContent?.startsWith("Use the new time:"),
    );
    await click(useNew!);
    await settled(() =>
      expect(recordedEdit(core, "replace")).toMatchObject({
        courseId: clashingCourse.id,
        offeringId: moved.id,
        termId: FALLBACK,
        toTermId: FALLBACK,
      }),
    );
  }, 60_000);
});

describe("required courses", () => {
  it("adds the classes chosen and leaves out what is settled or unticked", async () => {
    const row = (course: typeof eligible) => ({
      course,
      matched: [],
      placed: false,
      clashes: [],
      credits: 2,
    });
    const second = { ...clashing, id: "202600010", code: "CSC.T999-02" };
    const moved = { ...clashing, id: "202600012", code: "CSC.T777" };
    const elective = {
      ...eligible,
      id: "202600011",
      code: "CSC.T353",
      title: "Elective Lecture",
    };
    const offered = (id: string, code: string, title: string) => ({
      ...eligible,
      id,
      code,
      title,
    });
    const english = [
      offered("202600020", "LAE.E111-01", "English 1"),
      offered("202600021", "LAE.E111-02", "English 1"),
    ];
    const philosophy = offered("202600022", "LAH.H101", "Philosophy A");
    const art = offered("202600023", "LAH.H102", "Art A");
    const economics = [
      offered("202600024", "LAH.S109", "Economics A"),
      offered("202600025", "LAH.S109", "Economics A"),
    ];
    const course = (code: string, title: string, rest: object) => ({
      code,
      title,
      status: "open",
      terms: [],
      classes: [],
      picked: null,
      suggested: false,
      unready: {},
      recommended: false,
      credits: 2,
      trial: null,
      ...rest,
    });
    app = await mountPlanner({
      handle: finderHandler({ courses: [eligible] }, (command, _args, core) =>
        command === "required_courses"
          ? {
              departments: [{ id: "cs", name: "Computer Science", codes: [] }],
              department: "cs",
              levels: [200, 300],
              level: 200,
              courses: [
                course("CSC.T999", clashing.title, {
                  classes: [row(clashing), row(second)],
                  picked: clashing.id,
                  suggested: true,
                }),
                course("CSC.T252", eligible.title, {
                  classes: [row(eligible)],
                  picked: eligible.id,
                  suggested: true,
                }),
                course("CSC.T001", "Done Already", { status: "passed" }),
                course("CSC.T888", "Kept Lecture", { status: "held" }),
                // Taken in a quarter that is over, its grade still to come.
                course("CSC.T002", "Taken Lecture", {
                  status: "awaiting",
                  terms: ["2026-3Q"],
                }),
                // A trial its quarter's syllabus disagrees with.
                course("CSC.T777", "Moved Lecture", {
                  status: "needsChange",
                  trial: "trial-course",
                  classes: [row(moved)],
                  picked: moved.id,
                }),
                // A first-year course comes without a class.
                course("LAE.E111", "English 1", {
                  classes: english.map(row),
                }),
              ],
              // The rest of the table waits for a tick.
              electives: [
                course("CSC.T353", elective.title, {
                  classes: [row(elective)],
                  picked: elective.id,
                  recommended: true,
                }),
              ],
              groups: [
                {
                  kind: "humanities",
                  courses: [philosophy, art].map((offering) =>
                    course(offering.code, offering.title, {
                      classes: [row(offering)],
                      picked: offering.id,
                    }),
                  ),
                },
                // A trial its year's syllabus no longer offers.
                {
                  kind: "socialSciences",
                  courses: [
                    course("LAH.S114", "Disability Studies", {
                      status: "needsChange",
                      trial: "gone-trial",
                    }),
                    course("LAH.S109", "Economics A", {
                      classes: economics.map(row),
                    }),
                  ],
                },
              ],
              firstYear: { year: 2026, basis: "reference" },
              electivePassed: 4,
              electivePlanned: 0,
              guide:
                "https://www.titech.ac.jp/guide/guide_2026/gakubu1/pdf/27-17.pdf",
              catalogYears: Array(4).fill(Number(FALLBACK.slice(0, 4))),
              reads: FINDER_READS,
              seq: core.seq,
            }
          : command === "year_choices"
            ? { groups: [], moves: {}, reads: FINDER_READS, seq: core.seq }
            : undefined,
      ),
    });
    const { host, core } = app;
    await enablePlanning(app, false);
    await click(buttonByText(host, "Required courses")!);
    const dialog = await required(
      () =>
        document
          .querySelector<HTMLElement>(".requiredCourses li")
          ?.closest<HTMLElement>(".requiredCourses"),
      "the required courses",
    );
    expect(dialog.textContent).toContain("Passed");
    expect(dialog.textContent).toContain("Kept as a candidate or sat in on");
    expect(dialog.textContent).toContain("Awaiting grade · 2026 3Q");
    // A trial to change takes one of the year's classes from here, as a
    // class change of its draft.
    expect(dialog.textContent).toContain("Needs changing");
    await click(buttonByText(dialog, "Change to this class")!);
    await settled(() =>
      expect(recordedEdit(core, "replace")).toMatchObject({
        courseId: "trial-course",
        offeringId: moved.id,
      }),
    );
    // "Select all" covers what Core suggests: unticking one leaves it
    // mixed, and ticking or clearing all keeps the class chosen.
    const all = dialog.querySelector<HTMLElement>(
      ':scope > .uiCheckField [role="checkbox"]',
    )!;
    const allState = () => [
      all.getAttribute("aria-checked"),
      all.closest(".uiCheckField")?.textContent,
    ];
    expect(allState()).toEqual(["true", "Select all required (2/2)"]);
    const rowTick = (code: string) =>
      [...dialog.querySelectorAll<HTMLElement>("li")]
        .find((item) => item.textContent?.includes(code))!
        .querySelector<HTMLElement>('[role="checkbox"]')!;
    await click(rowTick("CSC.T252"));
    expect(allState()).toEqual(["mixed", "Select all required (1/2)"]);
    await chooseOption(
      dialog.querySelector<HTMLElement>(
        `[aria-label="Class of ${clashing.title}"]`,
      )!,
      second.id,
    );
    await click(all);
    expect(allState()).toEqual(["true", "Select all required (2/2)"]);
    await click(all);
    expect(allState()).toEqual(["false", "Select all required (0/2)"]);
    expect(buttonByText(dialog, "Add 0 courses")?.disabled).toBe(true);
    await click(all);
    const [electives, humanities, social] =
      dialog.querySelectorAll<HTMLElement>(".requiredSection");
    // Without an admission year, the first year's guide is a reference.
    expect(dialog.textContent).toContain(
      "No admission year set: shown from the study guide for students admitted in 2026, for reference",
    );
    expect(electives.textContent).toContain(
      "Electives (the rest of the table)",
    );
    expect(electives.textContent).toContain(
      "Electives at this level: 4 credits passed, 0 planned",
    );
    expect(buttonByText(electives, "Study guide")).toBeTruthy();
    expect(electives.querySelector(".uiTag")?.textContent).toBe("Recommended");
    const tick = electives.querySelector<HTMLElement>('[role="checkbox"]')!;
    expect(tick.getAttribute("aria-checked")).toBe("false");
    await click(tick);
    // A course without a class cannot be ticked until one is picked, which
    // ticks it.
    expect(rowTick("LAE.E111").hasAttribute("disabled")).toBe(true);
    await chooseOption(
      dialog.querySelector<HTMLElement>('[aria-label="Class of English 1"]')!,
      english[1].id,
    );
    expect(rowTick("LAE.E111").getAttribute("aria-checked")).toBe("true");
    // Of a 文系教養 group one course goes in: ticking another clears the
    // first.
    expect(humanities.textContent).toContain("Liberal arts (humanities)");
    await click(rowTick("LAH.H101"));
    await click(rowTick("LAH.H102"));
    expect(rowTick("LAH.H101").getAttribute("aria-checked")).toBe("false");
    // Another course of a group replaces its trial to change, note and all,
    // rather than joining it: picking its class adds nothing until Replace.
    expect(rowTick("LAH.S109").hasAttribute("disabled")).toBe(true);
    await chooseOption(
      dialog.querySelector<HTMLElement>('[aria-label="Class of Economics A"]')!,
      economics[1].id,
    );
    expect(rowTick("LAH.S109").getAttribute("aria-checked")).toBe("false");
    expect(buttonByText(dialog, "Add 5 courses")).toBeTruthy();
    await click(buttonByText(social, "Replace Disability Studies")!);
    await settled(() =>
      expect(planEdits(core, "replace").at(-1)).toMatchObject({
        courseId: "gone-trial",
        offeringId: economics[1].id,
      }),
    );
    await click(buttonByText(dialog, "Add 5 courses")!);
    await settled(() =>
      expect(recordedEdit(core, "add").offerings).toEqual([
        { id: second.id },
        { id: eligible.id },
        { id: english[1].id },
        { id: elective.id },
        { id: art.id },
      ]),
    );
    // The year's clashes come up next, here none.
    await settled(() =>
      expect(host.textContent).toContain("Nothing clashes this year."),
    );
  }, 60_000);
});

/* ------------------------------------------------------------------ *
 * The course editor, reached from the timetable's course panel.
 * ------------------------------------------------------------------ */

const periodField = () =>
  document.querySelector<HTMLElement>('[role="combobox"][aria-label="Period"]');

/** The period shown, without the select's arrow. */
const periodText = () => periodField()?.textContent?.replace(/⌄$/, "");

/** A course the person made, with one Monday meeting. */
function meetingCourse(
  meeting: Pick<
    Course["meetings"][number],
    "periods" | "startTime" | "endTime"
  >,
): Course {
  return {
    kind: "course",
    termId: FALLBACK,
    code: "CSC.T354",
    title: "Parallel programming",
    instructor: "Instructor",
    credits: 2,
    creditSplit: { lecture: 2, exercise: 0, lab: 0 },
    instructionLanguage: "en",
    color: "#355ba7",
    meetings: [{ days: [1], room: "W9-201", ...meeting }],
    source: { provider: "manual" },
    id: "course-1",
    editVersion: "opened-course",
    rev: 1,
    updatedAt: "2026-10-15T00:00:00Z",
    updatedBy: "test",
  } as Course;
}

async function openEditorFor(course: Course): Promise<MountedApp> {
  const mounted = await mountPlanner({
    workspace: workspaceFixture({
      courses: [course],
      planItems: [planItemFor(course)],
    }),
    // Core's placement actions for a course the person made.
    queries: plannerQueries([FALLBACK], {
      [course.id]: {
        owned: true,
        timetable: { kind: "manual", visible: true },
      },
    }),
  });
  await click(
    await required(
      () => mounted.host.querySelector<HTMLButtonElement>(".ttBlock.course"),
      "the placed course block",
    ),
  );
  const panelEdit = await required(
    () =>
      [
        ...mounted.host.querySelectorAll<HTMLButtonElement>(
          ".coursePanelFoot button",
        ),
      ].find((button) => (button.textContent ?? "").trim() === "Edit"),
    "the panel Edit action",
  );
  // Activated from the keyboard: jsdom has no layout, so a synthetic
  // pointerdown lands on the panel separator and takes focus first.
  panelEdit.focus();
  await act(async () => panelEdit.click());
  await required(periodField, "the course editor");
  return mounted;
}

/** Renames the course and saves, returning the intent the host recorded. */
async function saveEditor(core: FakeCore, selectValue?: string) {
  const title = document.querySelector<HTMLInputElement>(
    'input[placeholder="Parallel Programming"]',
  );
  if (!title) throw new Error("the title field is not ready");
  await typeInto(title, "Renamed course");
  if (selectValue) {
    await chooseOption(periodField()!, selectValue);
  }
  const save = [
    ...document.querySelectorAll<HTMLButtonElement>(".sheetActions button"),
  ].find((button) => (button.textContent ?? "").trim() === "Save");
  if (!save) throw new Error("the Save action is not ready");
  await click(save);
  return settled(() => {
    const intent = recordedIntent(core, "saveCourse") as {
      draft: {
        title: string;
        meetings: { periods: number[]; startTime: string; endTime: string }[];
      };
    };
    return intent;
  });
}

describe("the course editor", () => {
  it("keeps a cross-block period range when only the course details change", async () => {
    app = await openEditorFor(
      meetingCourse({
        periods: [1, 2, 3, 4],
        startTime: "08:50",
        endTime: "12:25",
      }),
    );

    expect(periodText()).toContain("1-4 · 08:50–12:25");

    const intent = await saveEditor(app.core);
    expect(intent.draft.title).toBe("Renamed course");
    expect(intent.draft.meetings[0].periods).toEqual([1, 2, 3, 4]);
  }, 60_000);

  it("keeps an explicit custom time as a custom meeting", async () => {
    app = await openEditorFor(
      meetingCourse({
        periods: [],
        startTime: "09:10",
        endTime: "10:20",
      }),
    );

    expect(periodText()).toBe("Custom time");

    const intent = await saveEditor(app.core);
    expect(intent.draft.meetings[0]).toMatchObject({
      periods: [],
      startTime: "09:10",
      endTime: "10:20",
    });
  }, 60_000);

  it("keeps a normal paired teaching slot period-backed", async () => {
    app = await openEditorFor(
      meetingCourse({
        periods: [1, 2],
        startTime: "08:50",
        endTime: "10:30",
      }),
    );

    expect(periodText()).toContain("1-2");

    const intent = await saveEditor(app.core);
    expect(intent.draft.meetings[0].periods).toEqual([1, 2]);
  }, 60_000);

  it("clears the periods only when Custom time is chosen", async () => {
    app = await openEditorFor(
      meetingCourse({
        periods: [1, 2, 3, 4],
        startTime: "08:50",
        endTime: "12:25",
      }),
    );

    const intent = await saveEditor(app.core, "custom");
    expect(intent.draft.meetings[0].periods).toEqual([]);
    expect(intent.draft.meetings[0].startTime).toBe("08:50");
  }, 60_000);

  it("returns focus to Edit when the editor is dismissed", async () => {
    // The Title field autofocuses as the drawer commits, before Radix's focus
    // scope records where focus came from, so the drawer records it itself.
    app = await openEditorFor(
      meetingCourse({
        periods: [1, 2],
        startTime: "08:50",
        endTime: "10:30",
      }),
    );
    const edit = [
      ...app.host.querySelectorAll<HTMLButtonElement>(
        ".coursePanelFoot button",
      ),
    ].find((button) => (button.textContent ?? "").trim() === "Edit")!;
    const drawer = document.querySelector<HTMLElement>('[role="dialog"]')!;
    expect(drawer.contains(document.activeElement)).toBe(true);

    await act(async () =>
      drawer.dispatchEvent(
        new KeyboardEvent("keydown", { key: "Escape", bubbles: true }),
      ),
    );
    await until(() =>
      expect(document.querySelector('[role="dialog"]')).toBeNull(),
    );
    await until(() => expect(document.activeElement).toBe(edit));
  }, 60_000);
});

/* ------------------------------------------------------------------ *
 * The year and quarter picker.
 * ------------------------------------------------------------------ */

describe("the year and quarter picker", () => {
  it("switches cached quarters before saving, saves the one stayed on and restores a failed selection", async () => {
    const workspace = workspaceFixture();
    workspace.terms = TERMS;
    workspace.selectedTerm = "2026-3Q";
    workspace.currentTerm = "2026-3Q";
    let failNextSelection = false;
    let rejectSelection: ((error: Error) => void) | undefined;
    // 2025 has a course of its own; 2026 lists `eligible`.
    const older = offering("202502431", "CSC.T262", "Older Lecture");
    const quarterCourse = (term: TermId) => ({
      ...meetingCourse({
        periods: [3, 4],
        startTime: "10:45",
        endTime: "12:25",
      }),
      id: term,
      termId: term,
      title: `Cached ${term}`,
    });
    const planner = plannerQueries(TERMS);
    // While set, a search waits for it before Core answers.
    let held: Promise<void> | undefined;
    const answer = finderHandler(
      { courses: [eligible], byYear: { 2025: [older] } },
      (command) => {
        if (command !== "commit" || !failNextSelection) return undefined;
        failNextSelection = false;
        return new Promise((_resolve, reject) => {
          rejectSelection = reject;
        });
      },
    );
    app = await mountPlanner({
      workspace,
      queries: {
        ...planner,
        // Core starts every search from the quarter on screen, whichever
        // it is.
        workspaceOverview: (query: unknown, core: FakeCore) => ({
          ...planner.workspaceOverview(query, core),
          defaultFinderKeys: ["curr"],
        }),
        planningWeek: (query: unknown) =>
          planningWeekFor({
            ...workspace,
            courses: [quarterCourse((query as { term: TermId }).term)],
          }),
      },
      handle: (command, args, core) =>
        command === "finder_query" && held
          ? held.then(() => answer(command, args, core))
          : answer(command, args, core),
      apply: (intent, core) => {
        if (intent.kind === "selectTerm")
          core.publish({
            ...core.workspace,
            selectedTerm: intent.termId as TermId,
          });
      },
    });
    const { host, core } = app;
    const searched = () =>
      core.commands("finder_query").at(-1)?.args.request as
        | {
            term: string;
            keys: string[];
            input: string;
            action?: FinderAction | null;
          }
        | undefined;
    const input = await enablePlanning(app);
    await typeInto(input, "graph");
    await clickSlot(app, 0, true);
    await settled(() =>
      expect(searched()).toMatchObject({
        term: "2026-3Q",
        keys: ["curr"],
        action: { kind: "toggleTime" },
      }),
    );
    const { key: time } = searched()!.action as { key: string };

    const expanded = await required(
      () => host.querySelector(".yearQuarterGroup.expanded .yearQuarterYear"),
      "the expanded year",
    );
    expect(expanded.textContent).toBe("2026");

    // Hovering a year leaves the toolbar as it is; clicking opens the year
    // but must not select a quarter.
    const past = host.querySelectorAll<HTMLElement>(".yearQuarterGroup")[0];
    const hover = new Event("pointerover", { bubbles: true });
    Object.defineProperty(hover, "pointerType", { value: "mouse" });
    await act(async () => past.dispatchEvent(hover));
    expect(
      host.querySelector(".yearQuarterGroup.expanded .yearQuarterYear")
        ?.textContent,
    ).toBe("2026");
    await click(past.querySelector<HTMLButtonElement>(".yearQuarterYear")!);

    expect(host.querySelectorAll(".yearQuarterGroup.expanded")).toHaveLength(1);
    expect(
      host.querySelector(".yearQuarterGroup.expanded .yearQuarterYear")
        ?.textContent,
    ).toBe("2025");
    expect(
      host
        .querySelector('[aria-label="2026 3Q"]')
        ?.getAttribute("aria-selected"),
    ).toBe("true");
    expect(
      core.intents.filter((candidate) => candidate.kind === "selectTerm"),
    ).toHaveLength(0);

    const quarter = await required(
      () => host.querySelector<HTMLButtonElement>('[aria-label="2025 2Q"]'),
      "the 2025 2Q quarter",
    );
    // Pin only this gesture's clock so a busy native build cannot turn the
    // assertion about the first click into an assertion after the quiet window.
    vi.useFakeTimers({
      toFake: ["setTimeout", "clearTimeout", "performance", "Date"],
    });
    try {
      await act(async () => {
        host
          .querySelector<HTMLButtonElement>('[aria-label="2025 1Q"]')!
          .click();
        host
          .querySelector<HTMLButtonElement>('[aria-label="2025 3Q"]')!
          .click();
        quarter.click();
      });
      // The last quarter shows at once; none is saved while the person
      // moves through them, since each save makes every view read again.
      expect(
        core.intents.filter((candidate) => candidate.kind === "selectTerm"),
      ).toHaveLength(0);
      expect(core.workspace.selectedTerm).toBe("2026-3Q");
      expect(
        host
          .querySelector('[aria-label="2025 2Q"]')
          ?.getAttribute("aria-selected"),
      ).toBe("true");
      await act(async () => vi.advanceTimersByTimeAsync(700));
    } finally {
      vi.useRealTimers();
    }

    await settled(() =>
      expect(
        host
          .querySelector('[aria-label="2025 2Q"]')
          ?.getAttribute("aria-selected"),
      ).toBe("true"),
    );
    expect(
      core.intents
        .filter((candidate) => candidate.kind === "selectTerm")
        .map((intent) => intent.termId),
    ).toEqual(["2025-2Q"]);
    expect(
      host.querySelector(".yearQuarterGroup.expanded .yearQuarterYear")
        ?.textContent,
    ).toBe("2025");
    failNextSelection = true;
    await click(
      host.querySelector<HTMLButtonElement>('[aria-label="2025 4Q"]')!,
    );
    await settled(() => expect(rejectSelection).toBeTypeOf("function"));
    expect(core.workspace.selectedTerm).toBe("2025-2Q");
    expect(
      host
        .querySelector('[aria-label="2025 4Q"]')
        ?.getAttribute("aria-selected"),
    ).toBe("true");
    expect(timetableTitles(host)).toContain("Cached 2025-4Q");
    await act(async () => rejectSelection!(new Error("Selection save failed")));
    await settled(() =>
      expect(
        host
          .querySelector('[aria-label="2025 2Q"]')
          ?.getAttribute("aria-selected"),
      ).toBe("true"),
    );
    expect(timetableTitles(host)).toContain("Cached 2025-2Q");
    // The search went along with its conditions as they were: what was
    // typed, the time picked and the quarter on screen's own condition.
    expect(input.isConnected).toBe(true);
    expect(input.value).toBe("graph");
    await settled(() =>
      expect(searched()).toMatchObject({
        term: "2025-2Q",
        input: "graph",
        keys: ["curr", time],
      }),
    );

    // A quarter condition the person removed is not brought back by the
    // next quarter.
    const quarterPill = await required(
      () =>
        [...host.querySelectorAll<HTMLButtonElement>(".finderPill")].find(
          (pill) => pill.textContent?.includes("curr"),
        ),
      "the quarter on screen's condition",
    );
    await click(quarterPill);
    await settled(() =>
      expect(searched()).toMatchObject({ term: "2025-2Q", keys: [time] }),
    );
    await click(
      host.querySelector<HTMLButtonElement>('[aria-label="2025 1Q"]')!,
    );
    await settled(() =>
      expect(searched()).toMatchObject({ term: "2025-1Q", keys: [time] }),
    );

    // A quarter the person named stays theirs on the next quarter too.
    await typeInto(input, "4Q");
    await act(async () => {
      input.dispatchEvent(
        new KeyboardEvent("keydown", { key: "Enter", bubbles: true }),
      );
    });
    await settled(() =>
      expect(searched()).toMatchObject({
        term: "2025-1Q",
        keys: [time],
        action: { kind: "commit", key: "4Q" },
      }),
    );
    await click(
      host.querySelector<HTMLButtonElement>('[aria-label="2025 2Q"]')!,
    );
    await settled(() =>
      expect(searched()).toMatchObject({ term: "2025-2Q", keys: [time, "4Q"] }),
    );

    // What is ticked stays with its year: another year shows and adds only
    // its own.
    const footer = () => host.querySelector(".finderFoot")?.textContent;
    const openQuarter = async (group: number, label: string) => {
      await click(
        host
          .querySelectorAll<HTMLElement>(".yearQuarterGroup")
          [group].querySelector<HTMLButtonElement>(".yearQuarterYear")!,
      );
      await click(
        await required(
          () =>
            host.querySelector<HTMLButtonElement>(`[aria-label="${label}"]`),
          label,
        ),
      );
    };
    await click(
      await required(
        () => host.querySelector<HTMLButtonElement>(`#finder-${older.id}`),
        "the 2025 course",
      ),
    );
    expect(footer()).toContain("1 selected");
    // Until the new quarter's results come, the last one's stay dimmed and
    // none of them is ticked or added to the new quarter.
    let release!: () => void;
    held = new Promise<void>((resolve) => {
      release = resolve;
    });
    await openQuarter(1, "2026 3Q");
    await required(
      () => host.querySelector(".finderResults.stale"),
      "the last quarter's results, dimmed",
    );
    const staleAdd = host.querySelector<HTMLButtonElement>(
      `#finder-${older.id}-add`,
    )!;
    expect(staleAdd.disabled).toBe(true);
    expect(
      host.querySelector<HTMLButtonElement>(`#finder-${older.id}`)?.disabled,
    ).toBe(true);
    await click(staleAdd);
    // Its syllabus still opens, to read; it adds nothing either.
    await click(
      host.querySelector<HTMLButtonElement>(`#finder-${older.id}-open`)!,
    );
    const panel = await required(
      () => host.querySelector<HTMLElement>(".coursePanel"),
      "the last quarter's class, opened",
    );
    const panelAdd = buttonByText(panel, "Add")!;
    expect(panelAdd.disabled).toBe(true);
    await click(panelAdd);
    expect(planEdits(core, "add")).toEqual([]);
    held = undefined;
    await act(async () => release());
    // The new quarter's results do not hold it: it is picked again there.
    await settled(() =>
      expect(panel.querySelector(".coursePanelNote")?.textContent).toBe(
        `Pick again from the new timetable: ${older.code}`,
      ),
    );
    expect(buttonByText(panel, "Add")!.disabled).toBe(true);
    await click(
      await required(
        () => host.querySelector<HTMLButtonElement>(`#finder-${eligible.id}`),
        "the 2026 course",
      ),
    );
    expect(footer()).toContain("1 selected");
    await openQuarter(0, "2025 2Q");
    await required(
      () => host.querySelector(`#finder-${older.id}[aria-checked="true"]`),
      "the 2025 course, still ticked",
    );
    await click(host.querySelector<HTMLButtonElement>(".finderFoot .primary")!);
    await settled(() =>
      expect(planEdits(core, "add")).toEqual([
        {
          kind: "add",
          termId: "2025-2Q",
          offerings: [{ id: older.id }],
          pickedIn: 2025,
        },
      ]),
    );
  }, 60_000);
});
