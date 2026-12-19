//! Cloud sync: the copies of the person's data in their own iCloud or Google
//! Drive, and the encrypted credential copy beside them. The transports a
//! shell brings are `ports`.

pub use app_jobs::cloud::{
    credentials::{
        CredentialBackup, CredentialBackupError, CredentialBackupState, PASSWORD_LENGTH,
    },
    document::{
        DocumentCloud, Providers, TaggedWorkspace, CLOUDKIT_ASSET_KEY, CLOUDKIT_CONTAINER,
        CLOUDKIT_RECORD_TYPE, CLOUD_FILE_NAME,
    },
    CloudProvider, CloudSync, CloudSyncError, Direction, RestorePreview, SyncState,
};

/// Google Drive, spoken to by Core itself.
pub mod google_drive {
    pub use app_jobs::cloud::google_drive::{GoogleDrive, Pkce, SCOPE, VAULT_ACCOUNT};
}
