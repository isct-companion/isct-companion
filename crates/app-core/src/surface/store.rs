//! The data on this device: opening it, hearing of changes, and its backups.

pub use app_local::{
    backup::{BackupError, BackupService},
    store::{DataError, DataStore},
};
pub use app_rules::workspace::{backup::parse_import, changes::WorkspaceChange};
