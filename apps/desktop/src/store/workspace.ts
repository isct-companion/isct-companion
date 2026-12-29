import { t } from "../i18n";
import { getDesktopBridge } from "../platform/desktop-bridge";
import type { WorkspaceChangedEvent } from "../platform/desktop-bridge";
import type { AcademicProfile, Workspace } from "../lib/model";
import type { ClassGroup } from "../generated/persistence";
import { repository } from "../storage/repository";
import type {
  CoreWorkspaceCommit,
  WorkspaceIntent,
} from "../lib/workspace-intents";
import type { WorkspaceChange } from "../generated/persistence";
import { requireAction } from "../platform/actions";
import { detectPlatform } from "../platform/capabilities";
import { createStore } from "zustand/vanilla";
import { changesCommitted, everythingChanged } from "../platform/query-client";
import { fetchRecords } from "../platform/records";

/** Workspace records live in the query cache. The store tracks writes and invalidations. */
export type WorkspaceState = {
  readonly status: "idle" | "loading" | "ready" | "error";
  /** Latest commit sequence per name and number of full reloads. The
   * finder refreshes its open page by the names its page read. */
  readonly viewRevisions: ViewRevisions;
  readonly error?: string;
};
export type ViewRevisions = Readonly<
  Partial<Record<WorkspaceChange | "all", number>>
>;
export type WorkspaceEdit = (draft: Workspace) => Workspace | void;
type SettingsFields = {
  [Key in keyof Workspace["settings"]]?: Workspace["settings"][Key] extends
    | unknown[]
    | undefined
    ? Workspace["settings"][Key] | null
    : Partial<Workspace["settings"][Key]> | null;
};

type WorkspaceService = {
  /** Whether Core's store answers: the settings records. */
  open(): Promise<void>;
  mutate(intent: WorkspaceIntent): Promise<CoreWorkspaceCommit>;
};

export function createWorkspaceStore(service: WorkspaceService) {
  const state = createStore<WorkspaceState>(() =>
    Object.freeze({
      status: "idle",
      viewRevisions: {},
    }),
  );
  let loading: Promise<void> | undefined;
  let writes: Promise<unknown> = Promise.resolve();
  const publish = (next: WorkspaceState) => {
    state.setState(Object.freeze(next), true);
  };
  const counted = (
    changes: readonly (WorkspaceChange | "all")[],
    seq?: number,
  ) => {
    const viewRevisions: Partial<Record<WorkspaceChange | "all", number>> = {
      ...state.getState().viewRevisions,
    };
    for (const change of changes)
      viewRevisions[change] =
        seq === undefined
          ? (viewRevisions[change] ?? 0) + 1
          : Math.max(viewRevisions[change] ?? 0, seq);
    return viewRevisions;
  };
  /** Refetches every answer: anything may have changed (an import, the
   * person's refresh). */
  const reload = () => {
    // Queued behind preceding writes, so the answers read include them.
    const operation = writes.then(() => {
      publish({
        ...state.getState(),
        status: "ready",
        viewRevisions: counted(["all"]),
        error: undefined,
      });
      everythingChanged();
    });
    writes = operation.catch(() => undefined);
    return operation;
  };
  const mutate = (intent: WorkspaceIntent) => {
    const operation = writes.then(async () => {
      // An intent made while the store opens waits for it.
      if (loading) await loading;
      if (state.getState().status !== "ready")
        throw new Error(t("workspace.workspaceIsNotReady"));
      try {
        const commit = await service.mutate(intent);
        changesCommitted(commit.changes, commit.seq);
        publish({
          ...state.getState(),
          viewRevisions: counted(commit.changes, commit.seq),
        });
        return commit;
      } catch (error) {
        // A saved row may have changed since the form read it (another
        // device, an agent): read what is stored now for the person to
        // review; never replay the failed intent.
        everythingChanged();
        throw error;
      }
    });
    writes = operation.catch(() => undefined);
    return operation;
  };
  const handleWorkspaceChanged = async (event: WorkspaceChangedEvent) => {
    changesCommitted(event.changes, event.seq);
    publish({
      ...state.getState(),
      viewRevisions: counted(event.changes, event.seq),
    });
  };
  return {
    getState: state.getState,
    getInitialState: state.getInitialState,
    subscribe: state.subscribe,
    initialize() {
      if (state.getState().status === "ready") return Promise.resolve();
      if (loading) return loading;
      publish({ ...state.getState(), status: "loading", error: undefined });
      loading = service
        .open()
        .then(() => {
          publish({
            ...state.getState(),
            status: "ready",
            error: undefined,
          });
        })
        .catch(() => {
          publish({
            ...state.getState(),
            status: "error",
            error: t("workspace.workspaceCouldNotBeOpened"),
          });
        })
        .finally(() => {
          loading = undefined;
        });
      return loading;
    },
    reload,
    handleWorkspaceChanged,
    mutate,
    async flush() {
      await writes;
      const error = state.getState().error;
      if (error) throw new Error(error);
    },
  };
}

const desktopBridge =
  typeof window === "undefined" ? undefined : getDesktopBridge();

/** Browser preview has no Core process: nothing to write against. */
export function createBrowserPreviewService(): WorkspaceService {
  return {
    async open() {},
    async mutate() {
      throw new Error(t("workspace.workspaceEditsNeedTheNative"));
    },
  };
}
const internalWorkspaceStore = createWorkspaceStore(
  desktopBridge
    ? {
        open: () => fetchRecords([]).then(() => undefined),
        mutate: (intent) => desktopBridge.mutateWorkspace(intent),
      }
    : createBrowserPreviewService(),
);

/** Read/lifecycle surface. Mutations are available only through workspaceActions. */
export const workspaceStore = {
  getState: internalWorkspaceStore.getState,
  getInitialState: internalWorkspaceStore.getInitialState,
  subscribe: internalWorkspaceStore.subscribe,
  initialize: internalWorkspaceStore.initialize,
  reload: internalWorkspaceStore.reload,
  handleWorkspaceChanged: internalWorkspaceStore.handleWorkspaceChanged,
  flush: internalWorkspaceStore.flush,
};

export const workspaceActions = {
  /** Read every answer in use again. */
  refreshSchool() {
    return internalWorkspaceStore.reload();
  },
  mutate(intent: WorkspaceIntent) {
    return internalWorkspaceStore.mutate(intent);
  },
  editAcademicProfile(shown: AcademicProfile, edited: AcademicProfile) {
    requireAction("edit-calendar-advanced", detectPlatform());
    return internalWorkspaceStore.mutate({
      kind: "editAcademicProfile",
      shown,
      edited,
    });
  },
  setStudyProfile(
    admissionYear: number | undefined,
    studyEnrollments: Workspace["academicProfile"]["studyEnrollments"],
  ) {
    requireAction("change-local-preference", detectPlatform());
    return internalWorkspaceStore.mutate({
      kind: "setStudyProfile",
      admissionYear: admissionYear ?? null,
      studyEnrollments: studyEnrollments ?? [],
    });
  },
  /** A settings form's edit. `shown` is the settings the form rendered:
   * Core stores only the fields the edit changed from them, and refuses a
   * changed field that is no longer stored as the form showed it. */
  editSettings(shown: Workspace["settings"], edit: WorkspaceEdit) {
    requireAction("change-local-preference", detectPlatform());
    const draft = structuredClone({ settings: shown }) as Workspace;
    const edited = (edit(draft) ?? draft).settings;
    return internalWorkspaceStore.mutate({
      kind: "updateSettings",
      shown,
      edited,
    });
  },
  /** Sets the named settings no form showed (an answer to a prompt, an OS
   * fact). Core merges nested fields into what is stored. */
  setSettings(fields: SettingsFields) {
    requireAction("change-local-preference", detectPlatform());
    return internalWorkspaceStore.mutate({
      kind: "updateSettings",
      edited: fields as Partial<Workspace["settings"]>,
    });
  },
  /** The red/white group of a semester's 物理学演習・実験 ("2026-3Q4Q"). */
  setClassGroup(semester: string, group: ClassGroup | null) {
    return internalWorkspaceStore.mutate({
      kind: "setClassGroup",
      semester,
      group,
    });
  },
  /** The timetable was compared with LMS; its cache TTL restarts now. */
  markTimetableReviewed() {
    return internalWorkspaceStore.mutate({ kind: "markTimetableReviewed" });
  },
  exportData() {
    return repository.export();
  },
  async importData(document: string) {
    if (!repository.import)
      throw new Error(t("workspace.thisRepositoryCannotImportAn"));
    await repository.import(document);
    await internalWorkspaceStore.reload();
  },
};

// A hot update of this module or of anything it imports makes a second store
// that nobody opens, and the shell would wait for it on an empty page.
if (import.meta.hot) import.meta.hot.accept(() => location.reload());
