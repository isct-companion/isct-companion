// @vitest-environment jsdom
import { createMemoryRouter } from "react-router";
import { afterEach, describe, expect, it, vi } from "vitest";

import {
  parseRoute,
  paths,
  routeRedirect,
  workspaceRoutes,
} from "@app/app/routes";
import { railPageOrder, shortcutHint, shortcutPage } from "@app/lib/shortcuts";
import { seedWorkspace, type Workspace } from "@app/lib/model";
import type {
  CoreWorkspaceCommit,
  WorkspaceIntent,
} from "@app/lib/workspace-intents";
import type {
  WorkspaceChange,
  RunView,
  SchoolSessionSnapshot,
  SyncSnapshot,
} from "@app/generated/persistence";
import type { SectionContext } from "@app/pages/settings/registry";
import {
  can,
  performAction,
  requireAction,
  type AppAction,
} from "@app/platform/actions";
import {
  detectPlatform,
  resolveCapabilities,
  type CapabilityRuntime,
} from "@app/platform/capabilities";
import {
  scheduleQueries,
  scheduleQuery,
  type ScheduleQuery,
} from "@app/platform/core-query";
import {
  createTauriDesktopBridge,
  getDesktopBridge,
  type InvokeNative,
  type ListenNative,
  type SchoolDownloadEvent,
  type WorkspaceChangedEvent,
} from "@app/platform/desktop-bridge";
import { finderQuery } from "@app/platform/finder-query";
import {
  changesCommitted,
  freshAnswer,
  queryClient,
  resetQueries,
  type CoreAnswer,
} from "@app/platform/query-client";
import { pageProgress, progressLine, runsFor } from "@app/platform/sync";
import { LocalRepository, SqliteRepository } from "@app/storage/repository";
import {
  createBrowserPreviewService,
  createWorkspaceStore,
  workspaceActions,
  workspaceStore,
} from "@app/store/workspace";
import {
  installFakeCore,
  workspaceFixture,
  type FakeCore,
  type FakeCoreOptions,
  schoolProfiles,
} from "@tests/harness";

/**
 * The workspace store, the read-model query caches it keys on, the repository
 * adapters, the route table and the platform contracts, grouped by behaviour.
 * The suites it replaces were one file per source module; the guarantees below
 * are the ones those files encoded.
 *
 * Nothing here mounts React: the store takes its transport as an argument and
 * `createTauriDesktopBridge` takes `invoke`/`listen`, so the real modules are
 * driven through their own seams. `installFakeCore` gives the real Tauri
 * `invoke` a scripted host for the repository and query-batch cases.
 */

// `getDesktopBridge` caches the bridge it builds on first use, so the
// browser-preview refusal has to run before any case installs a host.
describe("queries without a native host", () => {
  it("refuses schedule and finder reads instead of inventing data", async () => {
    await expect(
      scheduleQuery({ kind: "declaredCredits", term: "2026-3Q" }),
    ).rejects.toThrow();
    await expect(
      finderQuery({ year: 2026, term: "2026-3Q" }),
    ).rejects.toThrow();
  });
});

const hosts: FakeCore[] = [];

/** Installs the scripted Tauri host and restores the window afterwards. */
function installHost(options: FakeCoreOptions): FakeCore {
  const core = installFakeCore(options);
  hosts.push(core);
  return core;
}

afterEach(() => {
  for (const core of hosts.splice(0)) core.restore();
});

/** Lets the store's microtask chain reach a scripted host. */
const settle = () => new Promise<void>((resolve) => setTimeout(resolve, 0));

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((done) => {
    resolve = done;
  });
  return { promise, resolve };
}

/** A settings-form intent changing one preference of the seed settings. */
const appearance = (
  value: Workspace["settings"]["appearance"],
): WorkspaceIntent => ({
  kind: "updateSettings",
  shown: seedWorkspace().settings,
  edited: { ...seedWorkspace().settings, appearance: value },
});

type CoreHost = {
  service: {
    open(): Promise<void>;
    mutate(intent: WorkspaceIntent): Promise<CoreWorkspaceCommit>;
  };
  /** Every intent the store submitted, in order. */
  intents: WorkspaceIntent[];
  answerOpen(answer: Error): void;
  answerMutation(answer: Promise<void> | Error): void;
};

/** A recording Core for the store suite: whether the store opens, and the
 * commits of the intents. Records never reach the store; they live in the
 * query cache. */
function coreHost(): CoreHost {
  let seq = 0;
  let openAnswer: Error | undefined;
  const intents: WorkspaceIntent[] = [];
  const mutationAnswers: (Promise<void> | Error)[] = [];
  return {
    service: {
      async open() {
        if (openAnswer) throw openAnswer;
      },
      async mutate(intent) {
        intents.push(intent);
        const answer = mutationAnswers.shift();
        if (answer instanceof Error) throw answer;
        await answer;
        return { changes: ["settings"], seq: ++seq };
      },
    },
    intents,
    answerOpen(answer) {
      openAnswer = answer;
    },
    answerMutation(answer) {
      mutationAnswers.push(answer);
    },
  };
}

describe("opening the workspace", () => {
  it("reports an open failure and refuses to write before it opens", async () => {
    const host = coreHost();
    host.answerOpen(new Error("database locked"));
    const store = createWorkspaceStore(host.service);

    await store.initialize();

    expect(store.getState().status).toBe("error");
    await expect(store.flush()).rejects.toThrow();
    await expect(store.mutate(appearance("dark"))).rejects.toThrow();
    expect(host.intents).toEqual([]);
  });
});

describe("submitting coarse intents", () => {
  it("serializes rapid intents in the order they were made", async () => {
    const host = coreHost();
    const store = createWorkspaceStore(host.service);
    await store.initialize();
    const slow = deferred<void>();
    host.answerMutation(slow.promise);

    const first = store.mutate(appearance("dark"));
    const second = store.mutate(appearance("light"));
    await settle();
    expect(host.intents).toEqual([appearance("dark")]);
    slow.resolve();
    const [, lastCommit] = await Promise.all([first, second]);

    expect(host.intents).toEqual([appearance("dark"), appearance("light")]);
    expect(store.getState().viewRevisions.settings).toBe(lastCommit.seq);
  });
});

describe("recovering from a rejected write", () => {
  it("never replays a rejected intent and reads what is stored again", async () => {
    const host = coreHost();
    const store = createWorkspaceStore(host.service);
    await store.initialize();
    host.answerMutation(new Error("revision conflict"));
    const stale = vi.spyOn(queryClient, "invalidateQueries");

    await expect(store.mutate(appearance("dark"))).rejects.toThrow(
      "revision conflict",
    );

    // Replaying it could overwrite another writer's change, so Core heard
    // it exactly once; every answer is read again for the person to review.
    expect(host.intents).toHaveLength(1);
    expect(stale).toHaveBeenCalled();
    stale.mockRestore();
    await store.mutate(appearance("dark"));
  });
});

describe("browser preview", () => {
  it("opens without Core and refuses every mutation", async () => {
    const store = createWorkspaceStore(createBrowserPreviewService());
    await store.initialize();

    expect(store.getState().status).toBe("ready");
    await expect(store.mutate(appearance("dark"))).rejects.toThrow();
  });

  it("keeps the shipped store on the preview service", async () => {
    await workspaceStore.initialize();

    expect(workspaceStore.getState().status).toBe("ready");
    await expect(
      workspaceActions.mutate({ kind: "markTimetableReviewed" }),
    ).rejects.toThrow();
  });
});

describe("the query cache", () => {
  afterEach(resetQueries);

  it("invalidates only the answers that read a committed change", async () => {
    const answer = (reads: WorkspaceChange[]): CoreAnswer<number> => ({
      value: 1,
      reads,
      seq: 1,
    });
    await queryClient.fetchQuery({
      queryKey: ["calendar"],
      queryFn: async () => answer(["calendar", "settings"]),
    });
    await queryClient.fetchQuery({
      queryKey: ["tasks"],
      queryFn: async () => answer(["assignments", "settings"]),
    });

    changesCommitted(["calendar"], 2);

    const state = (key: string) => queryClient.getQueryState([key]);
    expect(state("calendar")?.isInvalidated).toBe(true);
    expect(state("tasks")?.isInvalidated).toBe(false);
    changesCommitted(["settings"], 3);
    expect(state("tasks")?.isInvalidated).toBe(true);
  });

  it("asks again for an answer older than the newest change heard", async () => {
    changesCommitted(["assignments"], 7);
    const seqs = [5, 6, 6, 7];
    const fresh = await queryClient.fetchQuery({
      queryKey: ["burst"],
      queryFn: ({ signal }) =>
        freshAnswer(async () => {
          const seq = seqs.shift()!;
          return { value: seq, reads: ["assignments"], seq };
        }, signal),
    });
    expect(fresh.seq).toBe(7);
  });

  it("stops an obsolete read before retrying or caching its answer", async () => {
    changesCommitted(["assignments"], 7);
    const controller = new AbortController();
    const read = deferred<CoreAnswer<number>>();
    const result = freshAnswer(() => read.promise, controller.signal);
    const rejected = expect(result).rejects.toMatchObject({
      name: "AbortError",
    });
    controller.abort();
    read.resolve({ value: 5, reads: ["assignments"], seq: 5 });
    await rejected;
  });
});

describe("schedule query batches", () => {
  it("returns a batch's values in query order and a single query's value", async () => {
    const queries: ScheduleQuery[] = [
      { kind: "declaredCredits", term: "2026-3Q" },
      { kind: "quarterRange", term: "2026-3Q" },
    ];
    installHost({
      workspace: workspaceFixture(),
      queries: {
        declaredCredits: 6,
        quarterRange: { from: "2026-09-28", to: "2026-12-02" },
      },
    });

    const values =
      await scheduleQueries<[number, { from: string; to: string }]>(queries);

    expect(values).toEqual([6, { from: "2026-09-28", to: "2026-12-02" }]);
    await expect(
      scheduleQuery<number>({ kind: "declaredCredits", term: "2026-3Q" }),
    ).resolves.toBe(6);
  });

  it("rejects a snapshot that does not answer each query in order", async () => {
    for (const values of [
      // Fewer values than queries.
      [],
      // A value of another kind in the query's place.
      [{ kind: "quarterRange", value: { from: "a", to: "b" } }],
    ]) {
      installHost({
        workspace: workspaceFixture(),
        handle: (command) =>
          command === "schedule_query" ? { revision: "r1", values } : undefined,
      });

      await expect(
        scheduleQueries([{ kind: "declaredCredits", term: "2026-3Q" }]),
      ).rejects.toThrow();
    }
  });

  it("accepts the academic-profile and academic-term query aliases", async () => {
    const profile = { name: "test", gradePath: [], years: [] };

    installHost({
      workspace: workspaceFixture(),
      handle: (command, args) => {
        if (command !== "schedule_query") return undefined;
        const coreKinds: Record<string, string> = {
          validateAcademicProfile: "academicProfile",
          academicTermForDate: "academicTerm",
        };
        const queries = args.queries as { kind: string }[];
        return {
          reads: [],
          seq: 0,
          values: queries.map((query) => ({
            kind: coreKinds[query.kind] ?? query.kind,
            value: query.kind === "validateAcademicProfile" ? true : "2026-3Q",
          })),
          hashes: queries.map((query) => query.kind),
        };
      },
    });

    await expect(
      scheduleQueries<[boolean, string]>([
        { kind: "validateAcademicProfile", profile },
        { kind: "academicTermForDate", date: "2026-10-01", profile },
      ]),
    ).resolves.toEqual([true, "2026-3Q"]);
  });

  it("retries a projection after the host answered with a failure", async () => {
    let attempts = 0;
    installHost({
      workspace: workspaceFixture(),
      handle: (command) => {
        if (command !== "schedule_query") return undefined;
        attempts += 1;
        if (attempts === 1) throw new Error("temporary failure");
        return {
          values: [{ kind: "declaredCredits", value: 4 }],
          reads: ["registrations", "settings"],
          seq: 0,
          hashes: ["4"],
        };
      },
    });

    await expect(
      scheduleQueries([{ kind: "declaredCredits", term: "2026-3Q" }]),
    ).rejects.toThrow("temporary failure");
    await expect(
      scheduleQueries([{ kind: "declaredCredits", term: "2026-3Q" }]),
    ).resolves.toEqual([4]);
  });
});

describe("local browser repository", () => {
  it("refuses export and import without the native app", async () => {
    const repository = new LocalRepository();

    await expect(repository.export()).rejects.toThrow();
    await expect(repository.import("{}")).rejects.toThrow();
  });
});

describe("SQLite repository", () => {
  it("returns Core's export untouched and leaves validating an import to Core", async () => {
    const exported = '{"kind":"IsctCompanion.local-backup"}';
    installHost({
      workspace: workspaceFixture(),
      handle: (command) => {
        if (command === "export_data") return exported;
        if (command === "import_data") throw new Error("core migration failed");
        return undefined;
      },
    });
    const repository = new SqliteRepository();

    expect(await repository.export()).toBe(exported);
    // A document that is not even JSON reaches Core, and Core's own reason
    // comes back instead of a local parse error.
    await expect(repository.import("not json at all")).rejects.toThrow(
      "core migration failed",
    );
  });
});

describe("shared workspace routes", () => {
  const desktop: SectionContext = {
    platform: "native-desktop",
    developer: true,
    extensionsAvailable: true,
  };

  it("round-trips page, section, course and assignment paths including encoded ids", () => {
    expect(parseRoute(paths.home()).page).toBe("home");
    expect(parseRoute(paths.web()).page).toBe("web");
    expect(parseRoute(paths.lectures()).courseId).toBeUndefined();
    expect(parseRoute(paths.settings("appearance")).section).toBe("appearance");

    const courseId = "中文 /?#%";
    const assignmentId = "task /?#%";
    expect(parseRoute(paths.lectures(courseId)).courseId).toBe(courseId);
    expect(parseRoute(paths.lectures(courseId, assignmentId))).toMatchObject({
      page: "lectures",
      courseId,
      assignmentId,
    });
  });

  it("maps page shortcuts to the platform's own modifier and skips pages the build lacks", () => {
    const key = (key: string, mods: Partial<KeyboardEvent> = {}) => ({
      key,
      metaKey: false,
      ctrlKey: false,
      altKey: false,
      shiftKey: false,
      ...mods,
    });
    const all = [...railPageOrder];
    // ⌘6 is the sixth rail page, not Settings; ⌘, is Settings.
    expect(shortcutPage(key("6", { metaKey: true }), "macos", all)).toBe(
      "pastExams",
    );
    expect(shortcutPage(key(",", { metaKey: true }), "macos", all)).toBe(
      "settings",
    );
    // Ctrl on a Mac and ⌘ (the Windows key) on Windows are not app shortcuts.
    expect(shortcutPage(key("1", { ctrlKey: true }), "macos", all)).toBe(
      undefined,
    );
    expect(shortcutPage(key("1", { metaKey: true }), "windows", all)).toBe(
      undefined,
    );
    expect(shortcutPage(key("2", { ctrlKey: true }), "windows", all)).toBe(
      "timetable",
    );
    expect(
      shortcutPage(key("2", { metaKey: true, shiftKey: true }), "macos", all),
    ).toBe(undefined);
    // A page this build does not show has no shortcut, and 7 is past the rail.
    const withoutTools = all.filter((page) => page !== "tools");
    expect(
      shortcutPage(key("5", { metaKey: true }), "macos", withoutTools),
    ).toBe(undefined);
    expect(shortcutPage(key("7", { metaKey: true }), "macos", all)).toBe(
      undefined,
    );
    // The hints name the same keys.
    expect(shortcutHint("pastExams", "macos")).toBe("⌘6");
    expect(shortcutHint("pastExams", "windows")).toBe("Ctrl+6");
    expect(shortcutHint("settings", "windows")).toBe("Ctrl+,");
    expect(shortcutHint("about", "macos")).toBe(undefined);
  });

  it("replaces a route this workspace, platform or developer setting cannot show", () => {
    const settingsHome = paths.settings("general");
    const cases: [
      string,
      Parameters<typeof routeRedirect>[1],
      string | undefined,
    ][] = [
      ["/", {}, paths.home()],
      ["/unknown?q=c&view=week", {}, `${paths.home()}?q=c&view=week`],
      [paths.settings(), {}, settingsHome],
      ["/settings/bad", {}, settingsHome],
      [paths.lectures("missing"), { courses: [] }, paths.lectures()],
      [
        paths.lectures("deleted", "a"),
        { courses: [{ id: "deleted", deletedAt: "now" }] },
        paths.lectures(),
      ],
      [paths.lectures("c"), { courses: [{ id: "c" }] }, undefined],
      [
        paths.settings("files"),
        { context: { ...desktop, platform: "browser-preview" } },
        settingsHome,
      ],
      [
        paths.settings("diagnostics"),
        { context: { ...desktop, developer: false } },
        settingsHome,
      ],
      // Experimental features no longer wait for developer options.
      [
        paths.settings("extensions"),
        { context: { ...desktop, developer: false } },
        undefined,
      ],
      [
        paths.settings("extensions"),
        { context: { ...desktop, extensionsAvailable: false } },
        settingsHome,
      ],
      // The academic calendar is nested under Study, not a top-level section.
      [paths.settings("calendar"), { context: desktop }, undefined],
    ];
    for (const [location, options, target] of cases)
      expect(routeRedirect(location, options), location).toBe(target);
  });

  it.each(["/", "/unknown", "/settings"])(
    "the data router replaces %s with the canonical path",
    async (initial) => {
      const router = createMemoryRouter(
        workspaceRoutes(() => null),
        {
          initialEntries: [`${initial}?q=c&view=week`],
        },
      );
      await new Promise<void>((resolve) => {
        const off = router.subscribe((state) => {
          if (state.initialized && state.navigation.state === "idle") {
            off();
            resolve();
          }
        });
      });

      expect(router.state.location.pathname).toBe(
        initial === "/settings" ? paths.settings("general") : paths.home(),
      );
      expect(router.state.location.search).toBe("?q=c&view=week");
      expect(router.state.historyAction).toBe("REPLACE");
      router.dispose();
    },
  );
});

describe("public action policy", () => {
  it.each<AppAction>(["edit-academic-data", "import-school", "push-cloud"])(
    "blocks %s in the browser preview but allows it on the native shell",
    (action) => {
      expect(can(action, "browser-preview").allowed).toBe(false);
      expect(() => requireAction(action, "browser-preview")).toThrow();
      expect(can(action, "native-desktop").allowed).toBe(true);
    },
  );

  it.each<AppAction>([
    "edit-calendar-advanced",
    "customize-school-site",
    "configure-unattended-schedule",
    "resolve-cloud-manually",
  ])("keeps %s desktop-only", (action) => {
    expect(can(action, "browser-preview").allowed).toBe(false);
    expect(can(action, "native-desktop").allowed).toBe(true);
  });

  it("does not run a blocked operation", async () => {
    let ran = false;

    await expect(
      performAction("import-school", "browser-preview", () => {
        ran = true;
        return 1;
      }),
    ).rejects.toThrow();
    expect(ran).toBe(false);

    await expect(
      performAction("view", "browser-preview", () => 7),
    ).resolves.toBe(7);
  });
});

const runtime = (
  overrides: Partial<CapabilityRuntime> = {},
): CapabilityRuntime => ({
  native: {
    schoolImport: true,
    schoolWeb: true,
    notifications: true,
    backgroundSchedule: true,
    cloudSync: true,
  },
  background: { scheduler: "off" },
  noBackendPush: true,
  ...overrides,
});

describe("runtime capabilities", () => {
  it("reports an active desktop schedule and acknowledged adapters as ready", () => {
    const capabilities = resolveCapabilities(
      "native-desktop",
      false,
      "granted",
      runtime({ background: { scheduler: "active" } }),
    );

    expect(capabilities["background-sync"].readiness).toBe("ready");
    expect(capabilities["site-customization"].support).toBe("supported");
  });

  it("does not claim native adapters exist until the runtime acknowledges them", () => {
    const capabilities = resolveCapabilities(
      "native-desktop",
      false,
      "default",
      runtime({ native: undefined }),
    );

    expect(capabilities["background-sync"].support).toBe("unknown");
    expect(capabilities["site-customization"].support).toBe("unknown");
  });

  it("describes browser preview without PWA capabilities", () => {
    const capabilities = resolveCapabilities(
      "browser-preview",
      false,
      "denied",
      runtime(),
    );

    expect(capabilities["background-sync"].support).toBe("unsupported");
    expect(capabilities["site-customization"].support).toBe("unsupported");
  });

  it("reports notification readiness from the granted permission", () => {
    expect(
      resolveCapabilities("native-desktop", false, "granted", runtime())[
        "local-notifications"
      ],
    ).toMatchObject({ support: "supported", readiness: "ready" });
    expect(
      resolveCapabilities("native-desktop", false, "denied", runtime())[
        "local-notifications"
      ],
    ).toMatchObject({
      support: "supported",
      readiness: "temporarily-unavailable",
    });
    expect(
      resolveCapabilities(
        "native-desktop",
        false,
        "granted",
        runtime({
          native: undefined,
        }),
      )["local-notifications"],
    ).toMatchObject({ support: "unsupported" });
    expect(
      resolveCapabilities(
        "native-desktop",
        false,
        "denied",
        runtime({
          native: {
            ...runtime().native!,
            notifications: false,
            notificationUnavailableReason:
              "settings.notification.developmentProcess",
          },
        }),
      )["local-notifications"],
    ).toMatchObject({
      support: "unsupported",
      reason: "settings.notification.developmentProcess",
    });
  });

  it("detects the platform from the injected native target", () => {
    expect(detectPlatform()).toBe("browser-preview");

    installHost({ workspace: workspaceFixture() });
    expect(detectPlatform()).toBe("native-desktop");
  });
});

type Invocation = { command: string; payload?: Record<string, unknown> };

/** Records every native command the bridge sends, then answers it. */
function invokeSeam(
  answer: (command: string, payload?: Record<string, unknown>) => unknown,
) {
  const calls: Invocation[] = [];
  const invoke: InvokeNative = async (command, payload) => {
    calls.push({ command, payload });
    return answer(command, payload);
  };
  return { invoke, calls };
}

/** Captures the handler the bridge registers and counts its unlistens. */
function listenerSeam() {
  const names: string[] = [];
  let deliver: ((value: unknown) => void) | undefined;
  let unlistens = 0;
  const listen = (async (event: string, callback: (value: unknown) => void) => {
    names.push(event);
    deliver = callback;
    return () => {
      unlistens += 1;
    };
  }) as ListenNative;
  return {
    listen,
    names,
    deliver(value: unknown) {
      deliver?.(value);
    },
    unlistens: () => unlistens,
  };
}

const snapshot = (generation: number, done: number): SyncSnapshot => ({
  generation,
  resetting: false,
  attention: {
    primary: { kind: "active", run: "run-1" },
    problem: null,
    busy: true,
  },
  runs: [
    {
      run: "run-1",
      dataset: "lms.course",
      label: { key: "sync.dataset.lms.course", args: {} },
      priority: "visible",
      done,
      total: 9,
      current: null,
      scope: "42",
      held: null,
      failure: null,
      retry: null,
    },
  ],
  sources: [],
  references: [],
});

describe("Tauri bridge contract", () => {
  it("sends hints under the `hint` argument the native command reads", async () => {
    const { invoke, calls } = invokeSeam(() => null);
    const bridge = createTauriDesktopBridge(invoke, listenerSeam().listen);

    await bridge.syncHint!({
      kind: "refresh",
      scope: { kind: "course", lmsCourseId: 42 },
    });
    await bridge.syncHint!({
      kind: "open",
      view: { kind: "finder", year: 2026 },
    });

    expect(calls).toEqual([
      {
        command: "sync_hint",
        payload: {
          hint: { kind: "refresh", scope: { kind: "course", lmsCourseId: 42 } },
        },
      },
      {
        command: "sync_hint",
        payload: {
          hint: { kind: "open", view: { kind: "finder", year: 2026 } },
        },
      },
    ]);
  });

  it("listens for sync snapshots before reading one and ignores a late stale read", async () => {
    let releaseRead: ((value: unknown) => void) | undefined;
    const { invoke } = invokeSeam((command) => {
      if (command === "sync_snapshot")
        return new Promise((resolve) => {
          releaseRead = resolve;
        });
      throw new Error(`unexpected command ${command}`);
    });
    const seam = listenerSeam();
    const bridge = createTauriDesktopBridge(invoke, seam.listen);

    const received: SyncSnapshot[] = [];
    const dispose = bridge.onSyncSnapshot!((value) => received.push(value));
    await settle();
    expect(seam.names).toEqual(["sync-snapshot"]);

    const current = snapshot(3, 5);
    seam.deliver(current);
    seam.deliver({ not: "a snapshot" });
    releaseRead?.(snapshot(2, 1));
    await settle();
    expect(received).toEqual([current]);

    dispose();
    seam.deliver(snapshot(4, 6));
    expect(received).toEqual([current]);
    expect(seam.unlistens()).toBe(1);
  });

  it("subscribes to school-web pages before resolving and drops malformed ones", async () => {
    const page = {
      site: "science-lms",
      revision: 7,
      url: "https://lms.s.isct.ac.jp/2025/my/",
      popups: 1,
      back: true,
      forward: false,
      notice: { url: null, reason: "offline" },
      access: {
        kind: "problem",
        problem: "storage",
        title: "web.signIn.storage",
        time: null,
        action: null,
      },
      signIn: false,
      byHand: false,
      account: null,
      otp: null,
      styles: null,
    };
    const seam = listenerSeam();
    const bridge = createTauriDesktopBridge(
      invokeSeam(() => undefined).invoke,
      seam.listen,
    );

    // The page subscription is registered by the time it resolves, so the
    // snapshot read next cannot miss a change.
    const pages: unknown[] = [];
    const dispose = await bridge.onSchoolWebPage!((next) => pages.push(next));
    expect(seam.names).toEqual(["school-web-page"]);
    seam.deliver({ ...page, revision: 8, back: "maybe" });
    seam.deliver({ ...page, revision: 8, access: { kind: "watching" } });
    seam.deliver({ ...page, revision: 9, notice: null });
    expect(pages).toEqual([{ ...page, revision: 9, notice: null }]);

    dispose();
    seam.deliver({ ...page, revision: 10 });
    expect(pages).toHaveLength(1);
  });

  it("filters school download events and disposes its listener", async () => {
    const seam = listenerSeam();
    const bridge = createTauriDesktopBridge(
      invokeSeam(() => undefined).invoke,
      seam.listen,
    );
    const path = "/Users/student/Downloads/LAIIAssignment1.pdf";

    const received: SchoolDownloadEvent[] = [];
    const dispose = bridge.onSchoolDownload!((event) => received.push(event));
    await settle();

    const site = "science-lms";
    seam.deliver({ site, state: "started", name: "a.docx" });
    seam.deliver({ site, state: "done", name: "a.docx", path });
    seam.deliver({ site, state: "failed", name: "a.docx" });
    seam.deliver({ site, state: "done", name: "a.docx" });
    seam.deliver({ site, state: "paused", name: "a.docx" });
    seam.deliver({ site, state: "done", name: 1, path });
    seam.deliver(null);
    expect(received).toEqual([
      { site, state: "started", name: "a.docx", path: undefined },
      { site, state: "done", name: "a.docx", path },
      { site, state: "failed", name: "a.docx", path: undefined },
    ]);

    dispose();
    seam.deliver({ site, state: "started", name: "b.docx" });
    expect(received).toHaveLength(3);
    expect(seam.unlistens()).toBe(1);
  });

  it("returns selected exam upload files and treats picker cancellation as null", async () => {
    const files = [
      { path: "grant-1", name: "page-1.png" },
      { path: "grant-2", name: "page-2.png" },
    ];
    const selected = createTauriDesktopBridge(
      invokeSeam((command) =>
        command === "exam_upload_pick_files" ? files : undefined,
      ).invoke,
      listenerSeam().listen,
    );
    const cancelled = createTauriDesktopBridge(
      invokeSeam(() => null).invoke,
      listenerSeam().listen,
    );

    await expect(
      selected.examUploadPickFiles!("Choose files"),
    ).resolves.toEqual(files);
    await expect(
      cancelled.examUploadPickFiles!("Choose files"),
    ).resolves.toBeNull();
  });

  it("rejects a native answer that is not the promised shape", async () => {
    const { invoke } = invokeSeam((command) => {
      switch (command) {
        case "delete_school_credentials":
          return "yes";
        case "request_notification_permission":
        case "notification_permission":
          return "maybe";
        case "sync_snapshot":
          return { runs: "later" };
        case "school_session_snapshot":
          return { revision: -1, states: {} };
        case "retry_school":
          return {
            revision: 2,
            profiles: {
              ...schoolProfiles("normal", "normal"),
              science: { state: "failed", problem: null },
            },
          };
        case "school_credential_status":
          return [];
        case "exam_upload_pick_files":
          return [{ name: "missing-grant.pdf" }];
        default:
          return undefined;
      }
    });
    const bridge = createTauriDesktopBridge(invoke, listenerSeam().listen);

    for (const call of [
      () => bridge.deleteSchoolCredentials("science"),
      () => bridge.requestNotificationPermission(),
      () => bridge.getNotificationPermission(),
      () => bridge.syncSnapshot!(),
      () => bridge.schoolSessionSnapshot(),
      () => bridge.retrySchool("science"),
      () => bridge.schoolCredentialStatus(),
      () => bridge.examUploadPickFiles!("Choose files"),
    ])
      await expect(call(), String(call)).rejects.toThrow();
  });

  it("filters malformed session snapshots and disposes its listener", async () => {
    const seam = listenerSeam();
    const bridge = createTauriDesktopBridge(
      invokeSeam(() => undefined).invoke,
      seam.listen,
    );
    const received: SchoolSessionSnapshot[] = [];
    const dispose = await bridge.onSchoolSession((snapshot) =>
      received.push(snapshot),
    );

    const valid = {
      revision: 2,
      profiles: schoolProfiles("normal", "normal"),
    };
    seam.deliver(valid);
    seam.deliver({ profile: "science", state: "active", revision: 3 });
    // An inherited object key cannot stand in for a Core state.
    seam.deliver({
      revision: 4,
      profiles: {
        ...valid.profiles,
        science: { ...valid.profiles.science, state: "toString" },
      },
    });
    seam.deliver({ revision: -1, profiles: valid.profiles });
    seam.deliver({
      revision: 5,
      profiles: { science: valid.profiles.science },
    });
    expect(received).toEqual([valid]);

    dispose();
    seam.deliver({ ...valid, revision: 6 });
    expect(received).toHaveLength(1);
    expect(seam.unlistens()).toBe(1);
  });

  it("forwards correlated workspace changes and filters malformed payloads", async () => {
    const seam = listenerSeam();
    const bridge = createTauriDesktopBridge(
      invokeSeam(() => undefined).invoke,
      seam.listen,
    );
    const received: WorkspaceChangedEvent[] = [];
    const dispose = await bridge.onWorkspaceChanged((event) =>
      received.push(event),
    );

    seam.deliver({ source: "user-intent", changes: ["settings"], seq: 4 });
    seam.deliver({ source: "mcp", changes: ["events"], seq: 5 });
    seam.deliver({
      source: "future-source",
      changes: ["future-change"],
      seq: 6,
    });
    seam.deliver({ source: 1, changes: [], seq: 7 });
    // Without its change names a shell could not tell what to read, and
    // without its sequence it could not tell which answers it outdates.
    seam.deliver({ source: "school-pull", seq: 7 });
    seam.deliver({ source: "school-pull", changes: [1], seq: 7 });
    seam.deliver({ source: "school-pull", changes: ["grades"] });
    seam.deliver(null);
    expect(received).toEqual([
      { source: "user-intent", changes: ["settings"], seq: 4 },
      { source: "mcp", changes: ["events"], seq: 5 },
      { source: "future-source", changes: ["future-change"], seq: 6 },
    ]);

    dispose();
    expect(seam.unlistens()).toBe(1);
  });

  it("unlistens a handler that was disposed before its registration resolved", async () => {
    let release: ((off: () => void) => void) | undefined;
    let unlistens = 0;
    const listen = (async () =>
      new Promise<() => void>((resolve) => {
        release = resolve;
      })) as ListenNative;
    const bridge = createTauriDesktopBridge(
      invokeSeam(() => undefined).invoke,
      listen,
    );

    const dispose = bridge.onSchoolWebNotice!(() => undefined);
    dispose();
    release?.(() => {
      unlistens += 1;
    });
    await settle();

    expect(unlistens).toBe(1);
  });
});

/* ------------------------------------------------------------------ *
 * Sync snapshot surfaces: which row of Core's snapshot a surface shows
 * ------------------------------------------------------------------ */

const run = (overrides: Partial<RunView>): RunView => ({
  run: "run",
  dataset: "lms.course",
  label: { key: "sync.dataset.lms.course", args: {} },
  priority: "visible",
  done: 0,
  total: null,
  current: null,
  scope: null,
  held: null,
  failure: null,
  retry: null,
  ...overrides,
});
const syncOf = (
  primary: SyncSnapshot["attention"]["primary"],
  ...runs: RunView[]
): SyncSnapshot => ({
  generation: 1,
  resetting: false,
  attention: { primary, problem: null, busy: primary?.kind === "active" },
  runs,
  sources: [],
  references: [],
});

describe("sync snapshot surfaces", () => {
  it("renders Core's selected work with the appropriate progress control", () => {
    expect(progressLine(syncOf(null))).toEqual({ kind: "idle" });

    const background = run({ priority: "background", total: 40 });
    expect(
      progressLine(syncOf({ kind: "active", run: background.run }, background)),
    ).toMatchObject({ kind: "background" });

    const unsized = run({});
    expect(
      progressLine(syncOf({ kind: "active", run: unsized.run }, unsized)),
    ).toMatchObject({ kind: "busy" });

    const sized = run({ done: 4, total: 9 });
    expect(
      progressLine(syncOf({ kind: "active", run: sized.run }, sized)),
    ).toEqual({ kind: "bar", run: sized, done: 4, total: 9 });

    const held = run({ held: { kind: "cellular" } });
    expect(
      progressLine(syncOf({ kind: "held", run: held.run }, held)),
    ).toMatchObject({ kind: "held", held: { kind: "cellular" } });
  });

  it("sums a page's runs by scope, and drops the total when any run's size is unknown", () => {
    const snapshot = syncOf(
      null,
      run({ run: "a", scope: "42", done: 2, total: 5 }),
      run({ run: "b", dataset: "lms.assign", scope: "42", done: 1, total: 1 }),
      run({ run: "c", scope: "43", done: 7, total: 7 }),
    );
    expect(
      pageProgress(runsFor(snapshot, ["lms.course", "lms.assign"], "42")),
    ).toEqual({ done: 3, total: 6 });
    expect(pageProgress(runsFor(snapshot, ["lms"]))).toEqual({
      done: 10,
      total: 13,
    });
    expect(
      pageProgress([run({ done: 1, total: 4 }), run({ done: 2 })]),
    ).toEqual({ done: 3, total: null });
    expect(pageProgress(runsFor(snapshot, ["kyomu"]))).toBeNull();
  });
});
