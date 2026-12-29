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
  cloudSyncState?(): Promise<CloudSyncState>;
  setCloudSyncProvider?(
    provider: CloudSyncProvider,
    enabled: boolean,
  ): Promise<CloudSyncState>;
  /** Ends the Drive sign-in open in the browser; turning Drive on then
   * answers with it still off. */
  cancelCloudSignIn?(): Promise<void>;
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
    cloudSyncState: () => result<CloudSyncState>("cloud_state"),
    setCloudSyncProvider: (provider, enabled) =>
      result<CloudSyncState>("set_cloud_enabled", { provider, enabled }),
    cancelCloudSignIn: () => invokeCommand("cancel_cloud_sign_in"),
    syncCloudNow: (direction) =>
      result<CloudSyncState>("sync_cloud", { direction }),
    setCloudSyncAutomatic: (automatic) =>
      result<CloudSyncState>("set_cloud_automatic", { automatic }),
    previewCloudRestore: (id) =>
      result<RestorePreview>("preview_cloud_restore", { id }),
    restoreCloudVersion: (id) =>
      result<CloudSyncState>("restore_cloud", { id }),
    onCloudSyncState: (callback) =>
      subscribe<CloudSyncState>(
        listen,
        "cloud-sync-state",
        (payload) =>
          payload && Array.isArray(payload.providers) ? payload : undefined,
        callback,
      ),
    cloudCredentialSyncState: () =>
      invokeCommand<CredentialBackupState>("credential_backup_state"),
    enableCloudCredentialSync: (password) =>
      booleanCommand("enable_credential_backup", { password }),
    changeCloudCredentialSyncPassword: (current, password) =>
      booleanCommand("change_credential_backup_password", {
        current,
        password,
      }),
    clearCloudCredentialSyncPassword: () =>
      booleanCommand("disable_credential_backup"),
    deleteCloudCredentialSync: () => booleanCommand("delete_credential_backup"),
  };
}
