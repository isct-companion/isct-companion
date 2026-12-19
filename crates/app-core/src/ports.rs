use crate::events::CoreEvent;
#[cfg(feature = "demo")]
pub(crate) use app_infra::vault::MemoryVault;
use thiserror::Error;

#[derive(Clone, Debug, Error, Eq, PartialEq)]
pub enum EventError {
    #[error("{0}")]
    Delivery(String),
}

pub trait EventSink: Send + Sync {
    fn emit(&self, event: CoreEvent) -> Result<(), EventError>;
}

pub use app_infra::vault::{vault_item, SecretError, SecretVault, VaultItem, VAULT_SERVICE};
