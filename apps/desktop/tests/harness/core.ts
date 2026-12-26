import type {
  CoreWorkspaceCommit,
  WorkspaceIntent,
} from "@app/lib/workspace-intents";
import {
  DEFAULT_REMINDER_LEAD_OPTIONS,
  type SyncSnapshot,
  type WorkspaceChange,
} from "@app/generated/persistence";
import type { Workspace } from "@app/lib/model";
import type { DesktopTool } from "@app/platform/desktop-bridge";
import { SCHEDULE_READS, schoolProfiles } from "./fixtures";

/**
 * A scripted stand-in for the Tauri host.
 *
 * Tests install it before the first `getDesktopBridge()` call, then drive the
 * application exactly as the shipped code does: real bridge, real query caches,
 * real store. Nothing is `vi.mock`ed, so a suite asserts behaviour instead of
 * asserting that a mock was called.
 */

export type CommandCall = {
  command: string;
  args: Record<string, unknown>;
  /** Invoke options, e.g. the headers of a raw (binary) request. */
  options?: { headers?: Record<string, string> };
};

/**
 * A read model, or a function that derives it from the live fake store. The
 * union keeps object literals assignable while still contextually typing the
 * function form, so `(_query, core) => …` needs no annotation.
 */
export type QueryAnswer =
  | ((query: unknown, core: FakeCore) => unknown)
  | Record<string, unknown>
  | unknown[]
  | string
  | number
  | boolean
  | null;

export type QueryTable = Record<string, QueryAnswer>;

export type FakeCoreOptions = {
  workspace: Workspace;
  /** The tools the scripted binary reports it was built with, as the native
   * bootstrap injects them. Default: the printer, which every desktop has. */
  tools?: readonly DesktopTool[];
  capabilities?: Record<string, unknown>;
  /** Answer `schedule_query` by query kind. Unlisted kinds resolve to null. */
  queries?: QueryTable;
  /** Script individual commands before falling through to handle and the defaults. */
  commands?: Record<
    string,
    (args: CommandCall["args"], core: FakeCore) => unknown
  >;
  /** Answer `finder_query`; the second argument is the live fake store. */
  finder?: (request: Record<string, unknown>, core: FakeCore) => unknown;
  /** Answer any other command; return `undefined` to fall through to null. */
  handle?: (
    command: string,
    args: Record<string, unknown>,
    core: FakeCore,
  ) => unknown;
  /** Apply an accepted mutation to the fake store. */
  apply?: (mutation: WorkspaceIntent, core: FakeCore) => void;
};

export type FakeCore = {
  /** Every command the application sent, in order. */
  calls: CommandCall[];
  /** The `intent` of every accepted `commit`, in order. */
  intents: WorkspaceIntent[];
  intentsOf<K extends WorkspaceIntent["kind"]>(
    kind: K,
  ): Extract<WorkspaceIntent, { kind: K }>[];
  /** Core's commit sequence; each `commit` advances it. */
  seq: number;
  workspace: Workspace;
  /** Replaces the stored workspace, as another client would. */
  publish(workspace: Workspace): void;
  /** What `commit` answers for the live store, for a `handle`
   * that commits by itself. */
  commit(): CoreWorkspaceCommit;
  /** Delivers a native event to every registered listener. A background
   * `workspace-changed` names its `changes`; the shell queries again what
   * reads them. */
  emit(event: string, payload: unknown): void;
  listenerCount(event: string): number;
  commands(name: string): CommandCall[];
  restore(): void;
};

type Listener = {
  id: number;
  event: string;
  callback: (payload: unknown) => void;
};

/** The scripted host does not know which tables an intent wrote, so a
 * commit reports every change name, like a whole read. */
const EVERY_CHANGE: WorkspaceChange[] = [
  "courses",
  "materials",
  "assignments",
  "registrations",
  "grades",
  "finder",
  "calendar",
  "exams",
  "plans",
  "events",
  "subscriptions",
  "scheduled-tasks",
  "settings",
  "freshness",
  "announcements",
];

/** The intents Core answers its plan history with. */
const PLAN_INTENTS: WorkspaceIntent["kind"][] = [
  "editPlan",
  "undoPlanEdit",
  "redoPlanEdit",
];

let nextCallbackId = 1;

export function installFakeCore(options: FakeCoreOptions): FakeCore {
  const calls: CommandCall[] = [];
  const intents: WorkspaceIntent[] = [];
  const listeners: Listener[] = [];
  const callbacks = new Map<number, (payload: unknown) => void>();

  const core: FakeCore = {
    calls,
    intents,
    intentsOf<K extends WorkspaceIntent["kind"]>(kind: K) {
      return intents.filter(
        (intent): intent is Extract<WorkspaceIntent, { kind: K }> =>
          intent.kind === kind,
      );
    },
    seq: 0,
    workspace: structuredClone(options.workspace),
    publish(workspace) {
      core.workspace = structuredClone(workspace);
    },
    commit() {
      return {
        changes: [...EVERY_CHANGE],
        seq: ++core.seq,
        planHistory: null,
        planStep: null,
      };
    },
    emit(event, payload) {
      // Core advances its commit sequence before it tells anyone about the
      // commit, so every answer read after the event carries at least the
      // event's `seq`. A scripted event naming a later seq moves it too;
      // otherwise the shell would rightly wait forever for a fresher answer.
      const seq = (payload as { seq?: unknown } | null)?.seq;
      if (event === "workspace-changed" && typeof seq === "number")
        core.seq = Math.max(core.seq, seq);
      // Tauri hands the listener its `Event` envelope, and the bridge adapter
      // destructures `{ payload }` from it. Delivering the bare payload would
      // silently drop every native event.
      for (const listener of [...listeners]) {
        if (listener.event === event) {
          listener.callback({ event, id: listener.id, payload });
        }
      }
    },
    listenerCount: (event) =>
      listeners.filter((listener) => listener.event === event).length,
    commands: (name) => calls.filter((call) => call.command === name),
    restore() {
      delete (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__;
      delete (window as unknown as Record<string, unknown>)
        .__TAURI_EVENT_PLUGIN_INTERNALS__;
      delete window.__ISCT_COMPANION_TOOLS__;
    },
  };

  /** Core's `records` answer: the named fields of the live store, with the
   * ones every answer carries. */
  const records = (fields: string[]) => {
    const live = {
      ...structuredClone(core.workspace),
      lmsCourses: [],
      freshness: {},
      pageAvailability: {},
      reminderLeadOptions: DEFAULT_REMINDER_LEAD_OPTIONS,
    } as Record<string, unknown>;
    const named = [
      ...fields,
      "settings",
      "reminderLeadOptions",
      "academicProfile",
      "deviceId",
      "selectedTerm",
      "currentTerm",
      "terms",
    ];
    return Object.fromEntries(
      named
        .filter((field) => field in live)
        .map((field) => [field, live[field]]),
    );
  };

  const answerQuery = (query: unknown): unknown => {
    if (!query || typeof query !== "object") return null;
    const kind = (query as { kind?: string }).kind;
    if (!kind) return null;
    if (kind === "announcements" && !options.queries?.announcements)
      return { active: [], pending: [] };
    if (kind === "records" && !options.queries?.records)
      return records((query as { fields: string[] }).fields);
    const entry = options.queries?.[kind];
    if (entry === undefined) return null;
    return typeof entry === "function"
      ? (entry as (value: unknown, core: FakeCore) => unknown)(query, core)
      : entry;
  };

  const planHistory = () => {
    const steps = intents.filter((i) => i.kind === "editPlan").length;
    return { undo: steps || null, redo: null };
  };

  const invoke = async (
    command: string,
    args: Record<string, unknown> = {},
    invokeOptions?: CommandCall["options"],
  ): Promise<unknown> => {
    calls.push({ command, args, options: invokeOptions });
    const scripted = options.commands;
    if (scripted && Object.hasOwn(scripted, command))
      return scripted[command](args, core);
    const custom = options.handle?.(command, args, core);
    if (custom !== undefined) return custom;
    switch (command) {
      case "plugin:event|listen": {
        const id = nextCallbackId++;
        const handlerId = args.handler as number;
        const callback = callbacks.get(handlerId);
        if (callback) {
          listeners.push({ id, event: String(args.event), callback });
        }
        return id;
      }
      case "plugin:event|unlisten": {
        const index = listeners.findIndex(
          (listener) => listener.id === args.eventId,
        );
        if (index >= 0) listeners.splice(index, 1);
        return null;
      }
      case "plugin:event|emit":
      case "plugin:event|emit_to":
        core.emit(String(args.event), args.payload);
        return null;
      case "commit": {
        const intent = args.intent as WorkspaceIntent;
        intents.push(intent);
        options.apply?.(intent, core);
        const commit = core.commit();
        if (!PLAN_INTENTS.includes(intent.kind)) return commit;
        // Core numbers each plan edit; the latest is the one Undo takes back.
        const history = planHistory();
        const step = intent.kind === "editPlan" ? history.undo : null;
        return { ...commit, planHistory: history, planStep: step };
      }
      case "schedule_query": {
        const queries = args.queries as Array<{ kind: string }>;
        const reads = new Set<WorkspaceChange>();
        for (const query of queries) {
          for (const change of query.kind === "announcements"
            ? (["announcements", "settings"] as const)
            : SCHEDULE_READS) {
            reads.add(change);
          }
        }
        const values = queries.map((query) => ({
          // This request returns a normalized value with a different tag,
          // matching WorkspaceQueryResult on the native side.
          kind:
            query.kind === "validateAcademicProfile"
              ? "academicProfile"
              : query.kind,
          value: answerQuery(query),
        }));
        return {
          reads: [...reads],
          seq: core.seq,
          values,
          // Core's digest of each value; the content itself stands in.
          hashes: values.map(({ value }) => JSON.stringify(value) ?? ""),
        };
      }
      case "finder_query":
        return (
          options.finder?.(args.request as Record<string, unknown>, core) ??
          null
        );
      case "check_app_update":
      case "set_app_update_aside":
        return;
      case "app_update_state":
        return {
          phase: "current",
          version: "1.0.0",
          signedUpdates: true,
          releaseUrl:
            "https://github.com/isct-companion/isct-companion/releases/latest",
        };
      case "runtime_capabilities":
        return options.capabilities ?? {};
      case "notification_permission":
        return core.workspace.settings.notifications.localPermission;
      case "leave_school_web":
      case "hide_school_web":
      case "configure_school_web_policy":
      case "set_school_web_zoom":
      case "set_school_web_bounds":
      case "set_kyomu_guide":
      case "reload_school_web":
      case "navigate_school_web":
      case "school_web_back":
      case "school_web_forward":
        return true;
      case "open_school_site": {
        const entry = args.entry as { kind: string; url?: string };
        return {
          site: args.site,
          url: entry.url ?? "https://portal.isct.ac.jp/resident",
          phase: "pageLoaded",
        };
      }
      case "resolve_school_url": {
        const url = String(args.url);
        return {
          site: url.includes("lms") ? "science-lms" : args.site,
          url,
        };
      }
      case "school_session_snapshot":
        return {
          revision: 0,
          profiles: schoolProfiles("not-configured", "not-configured"),
        };
      case "school_credential_status":
        return emptyCredentialStatus();
      case "sync_snapshot":
        return idleSync();
      case "sync_hint":
        return null;
      case "plan_history":
        return planHistory();
      default:
        return null;
    }
  };

  window.__ISCT_COMPANION_TOOLS__ = options.tools ?? ["campus-printer"];
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
    invoke,
    transformCallback(callback: (payload: unknown) => void) {
      const id = nextCallbackId++;
      callbacks.set(id, callback);
      return id;
    },
    unregisterCallback(id: number) {
      callbacks.delete(id);
    },
    convertFileSrc: (path: string) => `asset://localhost/${path}`,
    metadata: {
      currentWindow: { label: "main" },
      currentWebview: { label: "main" },
    },
  };
  (
    window as unknown as Record<string, unknown>
  ).__TAURI_EVENT_PLUGIN_INTERNALS__ = {
    // The listener stays in Core's event table until plugin:event|unlisten.
    unregisterListener() {},
  };
  // `@tauri-apps/api/core`'s `isTauri()` reads this, and production code such as
  // the OCR pipeline refuses to run without it.
  (globalThis as unknown as Record<string, unknown>).isTauri = true;
  (window as unknown as Record<string, unknown>).isTauri = true;

  return core;
}

type Fields = Record<string, unknown>;
const isFields = (value: unknown): value is Fields =>
  typeof value === "object" && value !== null && !Array.isArray(value);

/** `settings` after an `updateSettings` intent, stored the way Core stores
 * one (`apply_form_edit`): only the fields `edited` changed from `shown`,
 * nested objects merged into what is stored, a dropped or null field
 * cleared. */
function settingsAfter(
  settings: Workspace["settings"],
  intent: Extract<WorkspaceIntent, { kind: "updateSettings" }>,
): Workspace["settings"] {
  const patch = (shown: Fields, edited: Fields): Fields => {
    const changes: Fields = {};
    for (const key of new Set([
      ...Object.keys(shown),
      ...Object.keys(edited),
    ])) {
      const [before, after] = [shown[key], edited[key]];
      if (after === undefined) changes[key] = null;
      else if (isFields(before) && isFields(after)) {
        const nested = patch(before, after);
        if (Object.keys(nested).length) changes[key] = nested;
      } else if (JSON.stringify(before) !== JSON.stringify(after))
        changes[key] = after;
    }
    return changes;
  };
  const apply = (target: Fields, part: Fields) => {
    for (const [key, value] of Object.entries(part)) {
      if (value === null) delete target[key];
      else if (isFields(value) && isFields(target[key]))
        apply(target[key] as Fields, value);
      else target[key] = value;
    }
  };
  const next = structuredClone(settings) as unknown as Fields;
  apply(next, patch((intent.shown ?? {}) as Fields, intent.edited as Fields));
  return next as unknown as Workspace["settings"];
}

/** An `apply` that commits a settings edit and leaves other intents alone. */
export function applySettings(intent: WorkspaceIntent, core: FakeCore): void {
  if (intent.kind === "updateSettings")
    core.publish({
      ...core.workspace,
      settings: settingsAfter(core.workspace.settings, intent),
    });
}

/** Core's planner with nothing running and no source read yet. */
function idleSync(): SyncSnapshot {
  return {
    generation: 1,
    resetting: false,
    attention: { primary: null, problem: null, busy: false },
    runs: [],
    sources: ["lms", "kyomu"].map((source) => ({
      source,
      lastUpdated: null,
      running: false,
      held: null,
      failure: null,
      retry: null,
      session: null,
      maintenance: null,
      status: {
        state: { kind: "never-checked" },
        checkedAt: null,
        changedAt: null,
      },
    })),
    references: [],
  };
}

function emptyCredentialStatus() {
  const profile = {
    availability: "not-configured",
    saved: false,
    username: "",
    hasOtp: false,
    hasMatrix: false,
  };
  return { science: profile, tokyoTech: { ...profile } };
}

export function deferred<T = void>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((done) => {
    resolve = done;
  });
  return { promise, resolve };
}

export function sent(core: FakeCore, name: string, index = 0) {
  const call = core.commands(name)[index];
  if (!call) throw new Error(`Missing ${name} call #${index + 1}`);
  return call.args;
}

export function syncSnapshot(
  generation: number,
  runs: unknown[],
  run: string,
  sources: unknown[] = [],
) {
  return {
    generation,
    resetting: false,
    attention: {
      primary: runs.length ? { kind: "active", run } : null,
      problem: null,
      busy: runs.length > 0,
    },
    runs,
    sources,
    references: [],
  };
}
