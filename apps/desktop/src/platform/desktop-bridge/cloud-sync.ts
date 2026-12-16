import type {
  CoreFailure,
  CredentialBackupState,
} from "../../generated/persistence";
import { subscribe, type BridgeCommands, type ListenNative } from "./helpers";

/** Automatic sync, per device; contract in slotledger approach/cloud-upload-queue. */
export type CloudSyncProvider = "icloud" | "google-drive";
export type CloudSyncVersion = {
  id: string;
  provider: CloudSyncProvider;
  savedAt: string;
  device: string;
  version?: string;
};
/** One restore-list row: a version merged across clouds (Core's history). */
export type CloudSyncHistoryEntry = {
  id: string;
  savedAt: string;
  /** The device's name, or its kind (Mac, Windows, iPhone, Android). */
  device: string;
  providers: CloudSyncProvider[];
};
type CloudSyncTask = {
  id: string;
  direction: "upload" | "pull";
  version: string;
  createdAt: string;
  deliveries: {
    provider: CloudSyncProvider;
    status: "pending" | "running" | "completed";
    attempts: number;
    retryAt: number;
    failure?: CoreFailure;
  }[];
};
export type CloudSyncState = {
  syncing: boolean;
  automatic?: boolean;
  localVersion?: string;
  tasks?: CloudSyncTask[];
  providers: {
    provider: CloudSyncProvider;
    enabled: boolean;
    lastSyncedAt?: string;
    syncedVersion?: string;
    failure?: CoreFailure;
  }[];
  /** Earlier cloud copies as each cloud lists them. */
  versions: CloudSyncVersion[];
  /** The restore list, newest first, merged and thinned by Core. */
  history?: CloudSyncHistoryEntry[];
  /** Nothing on this device is missing from the restore list (Core). */
  uploaded?: boolean;
};

/** What a restore changes, item by item (Core's restore_preview). */
export type RestoreText =
  | { kind: "text"; text: string }
  | { kind: "label"; key: string }
  | { kind: "date"; date: string }
  /** `#rrggbb`, shown as a swatch. */
  | { kind: "color"; color: string };
export type RestoreField = {
  name: RestoreText | null;
  /** Each side as words shown side by side; both empty when the value is no
   * short text. */
  before: RestoreText[];
  after: RestoreText[];
};
export type RestoreItem = {
  /** What sort of thing it is: a course, a class day, a setting. */
  category: RestoreText;
  name: RestoreText;
  detail: RestoreText | null;
  fields: RestoreField[];
};
export type RestoreEffect = "returned" | "changed" | "removed";
export type RestoreSection = {
  effect: RestoreEffect;
  title: RestoreText;
  items: RestoreItem[];
};
export type RestorePreview = {
  /** No sections: the version holds what this device shows now. */
  changes: { sections: RestoreSection[] };
  /** This device holds edits no cloud backup has. */
  unsaved: boolean;
};

export interface CloudSyncBridge {
  cloudLifecycle?(kind: "foreground" | "background"): Promise<void>;
  cloudSyncState?(): Promise<CloudSyncState>;
  setCloudSyncProvider?(
    provider: CloudSyncProvider,
    enabled: boolean,
  ): Promise<CloudSyncState>;
  syncCloudNow?(direction: "upload" | "pull"): Promise<CloudSyncState>;
  setCloudSyncAutomatic?(automatic: boolean): Promise<CloudSyncState>;
  previewCloudRestore?(id: string): Promise<RestorePreview>;
  restoreCloudVersion?(id: string): Promise<CloudSyncState>;
  onCloudSyncState?(callback: (state: CloudSyncState) => void): () => void;
  cloudCredentialSyncState(): Promise<CredentialBackupState>;
  /** Restores the Drive copy with `password`; without one, uploads this
   * device's logins under `password`, a new one. */
  enableCloudCredentialSync(password: string): Promise<boolean>;
  /** Encrypts the copy again under `password`, once `current` opened it. */
  changeCloudCredentialSyncPassword(
    current: string,
    password: string,
  ): Promise<boolean>;
  /** Forgets this device's password; the copy stays. */
  clearCloudCredentialSyncPassword(): Promise<boolean>;
  /** Deletes the copy, which turns the sync off on every device. */
  deleteCloudCredentialSync(): Promise<boolean>;
}

export function cloudSyncCommands(
  { result, invokeCommand, booleanCommand }: BridgeCommands,
  listen: ListenNative,
): CloudSyncBridge {
  return {
    cloudLifecycle: (kind) => invokeCommand("cloud_lifecycle", { kind }),
    cloudSyncState: () => result<CloudSyncState>("cloud_sync_state"),
    setCloudSyncProvider: (provider, enabled) =>
      result<CloudSyncState>("set_cloud_sync_provider", { provider, enabled }),
    syncCloudNow: (direction) =>
      result<CloudSyncState>("sync_cloud_now", { direction }),
    setCloudSyncAutomatic: (automatic) =>
      result<CloudSyncState>("set_cloud_sync_automatic", { automatic }),
    previewCloudRestore: (id) =>
      result<RestorePreview>("preview_cloud_restore", { id }),
    restoreCloudVersion: (id) =>
      result<CloudSyncState>("restore_cloud_version", { id }),
    onCloudSyncState: (callback) =>
      subscribe<CloudSyncState>(
        listen,
        "cloud-sync-state",
        (payload) =>
          payload && Array.isArray(payload.providers) ? payload : undefined,
        callback,
      ),
    cloudCredentialSyncState: () =>
      invokeCommand<CredentialBackupState>("cloud_credential_sync_state"),
    enableCloudCredentialSync: (password) =>
      booleanCommand("enable_cloud_credential_sync", { password }),
    changeCloudCredentialSyncPassword: (current, password) =>
      booleanCommand("change_cloud_credential_sync_password", {
        current,
        password,
      }),
    clearCloudCredentialSyncPassword: () =>
      booleanCommand("clear_cloud_credential_sync_password"),
    deleteCloudCredentialSync: () =>
      booleanCommand("delete_cloud_credential_sync"),
  };
}
