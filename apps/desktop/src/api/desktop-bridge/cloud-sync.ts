import type {
  CloudProvider,
  CloudSyncState,
  CredentialBackupState,
  RestorePreview,
} from '@app/generated/persistence'
import { subscribe, type BridgeCommands, type ListenNative } from './helpers'

export interface CloudSyncBridge {
  setCloudSyncProvider(provider: CloudProvider, enabled: boolean): Promise<CloudSyncState>
  /** Whether turning Drive on needs no sign-in in the browser. */
  googleDriveSignedIn(): Promise<boolean>
  /** Ends the Drive sign-in that turning it on waits for; Drive stays off. */
  cancelCloudSignIn(): Promise<boolean>
  syncCloudNow(direction: 'upload' | 'pull'): Promise<CloudSyncState>
  setCloudSyncAutomatic(automatic: boolean): Promise<CloudSyncState>
  previewCloudRestore(id: string): Promise<RestorePreview>
  restoreCloudVersion(id: string): Promise<CloudSyncState>
  /** The state now, then after every change; `failed` when it could not be
   * read. */
  onCloudSyncState(
    callback: (state: CloudSyncState) => void,
    failed?: (error: unknown) => void
  ): () => void
  cloudCredentialSyncState(): Promise<CredentialBackupState>
  /** Restores the Drive copy with `password`; without one, uploads this
   * device's logins under `password`, a new one. */
  enableCloudCredentialSync(password: string): Promise<boolean>
  /** Encrypts the copy again under `password`, once `current` opened it. */
  changeCloudCredentialSyncPassword(current: string, password: string): Promise<boolean>
  /** Forgets this device's password; the copy stays. */
  clearCloudCredentialSyncPassword(): Promise<boolean>
  /** Deletes the copy, which turns the sync off on every device. */
  deleteCloudCredentialSync(): Promise<boolean>
}

export const cloudSyncCommands = (
  { result, invokeCommand, booleanCommand }: BridgeCommands,
  listen: ListenNative
): CloudSyncBridge => ({
  setCloudSyncProvider: (provider, enabled) =>
    result<CloudSyncState>('set_cloud_enabled', { provider, enabled }),
  googleDriveSignedIn: () => booleanCommand('google_drive_signed_in'),
  cancelCloudSignIn: () => booleanCommand('cancel_cloud_sign_in'),
  syncCloudNow: (direction) => result<CloudSyncState>('sync_cloud', { direction }),
  setCloudSyncAutomatic: (automatic) =>
    result<CloudSyncState>('set_cloud_automatic', { automatic }),
  previewCloudRestore: (id) => result<RestorePreview>('preview_cloud_restore', { id }),
  restoreCloudVersion: (id) => result<CloudSyncState>('restore_cloud', { id }),
  onCloudSyncState: (callback, failed) =>
    subscribe<CloudSyncState>(
      listen,
      'cloud-sync-state',
      (payload) => (payload && Array.isArray(payload.providers) ? payload : undefined),
      callback,
      () => result<CloudSyncState>('cloud_state'),
      failed
    ),
  cloudCredentialSyncState: () =>
    invokeCommand<CredentialBackupState>('credential_backup_state'),
  enableCloudCredentialSync: (password) =>
    booleanCommand('enable_credential_backup', { password }),
  changeCloudCredentialSyncPassword: (current, password) =>
    booleanCommand('change_credential_backup_password', {
      current,
      password,
    }),
  clearCloudCredentialSyncPassword: () => booleanCommand('disable_credential_backup'),
  deleteCloudCredentialSync: () => booleanCommand('delete_credential_backup'),
})
