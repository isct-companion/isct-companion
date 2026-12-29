import { t } from "@app/i18n";
import { desktopBridge } from "@app/api/desktop-bridge";
import type { AcademicProfile, Workspace } from "@app/lib/model";
import type { ClassGroup } from "@app/generated/persistence";
import type {
  CoreWorkspaceCommit,
  WorkspaceIntent,
} from "@app/lib/workspace-intents";
import { createStore } from "zustand/vanilla";
import { changesCommitted, everythingChanged } from "@app/api/query-client";
import { invoke } from "@app/api/native-error";
import { fetchRecords } from "@app/api/records";

/** Workspace records live in the query cache. The store tracks whether
 * Core's store opened, and keeps writes in order. */
export type WorkspaceState = {
  readonly status: "idle" | "loading" | "ready" | "error";
  readonly error?: string;
};
type SettingsFields = {
  [Key in keyof Workspace["settings"]]?: Workspace["settings"][Key] extends
    unknown[] | undefined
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
    }),
  );
  let loading: Promise<void> | undefined;
  let writes: Promise<unknown> = Promise.resolve();
  const publish = (next: WorkspaceState) => {
    state.setState(Object.freeze(next), true);
  };
  /** Refetches every answer: anything may have changed (an import, the
   * person's refresh). */
  const reload = () => {
    // Queued behind preceding writes, so the answers read include them.
    const operation = writes.then(() => {
      publish({
        ...state.getState(),
        status: "ready",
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
    mutate,
    async flush() {
      await writes;
      const error = state.getState().error;
      if (error) throw new Error(error);
    },
  };
}

const internalWorkspaceStore = createWorkspaceStore({
  open: () => fetchRecords([]).then(() => undefined),
  mutate: (intent) => desktopBridge.mutateWorkspace(intent),
});

/** Read/lifecycle surface. Mutations are available only through workspaceActions. */
export const workspaceStore = {
  getState: internalWorkspaceStore.getState,
  getInitialState: internalWorkspaceStore.getInitialState,
  subscribe: internalWorkspaceStore.subscribe,
  initialize: internalWorkspaceStore.initialize,
  reload: internalWorkspaceStore.reload,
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
    return internalWorkspaceStore.mutate({
      kind: "setStudyProfile",
      admissionYear: admissionYear ?? null,
      studyEnrollments: studyEnrollments ?? [],
    });
  },
  /** A settings form's edit. `shown` is the settings the form rendered:
   * Core stores only the fields the edit changed from them, and refuses a
   * changed field that is no longer stored as the form showed it. */
  editSettings(
    shown: Workspace["settings"],
    edit: (draft: Workspace["settings"]) => void,
  ) {
    const edited = structuredClone(shown);
    edit(edited);
    return internalWorkspaceStore.mutate({
      kind: "updateSettings",
      shown,
      edited,
    });
  },
  /** Sets the named settings no form showed (an answer to a prompt, an OS
   * fact). Core merges nested fields into what is stored. */
  setSettings(fields: SettingsFields) {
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
  exportData: () => invoke<string>("export_backup"),
  async importData(document: string) {
    await invoke<void>("import_backup", { document });
    await internalWorkspaceStore.reload();
  },
};
