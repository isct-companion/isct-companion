//! The page the person last looked at, kept on disk for the next start. What
//! of an address may be written is the caller's to decide.

use crate::files::durable_replace;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::{io, path::Path};

#[derive(Deserialize, Serialize)]
pub struct LastPage<S> {
    pub site: S,
    pub url: String,
}

impl<S: Serialize + DeserializeOwned> LastPage<S> {
    pub fn read(path: &Path) -> Option<Self> {
        serde_json::from_slice(&std::fs::read(path).ok()?).ok()
    }

    pub fn write(&self, path: &Path) -> io::Result<()> {
        durable_replace(path, &serde_json::to_vec(self)?)
    }
}

/// Removes the record, if there is one.
pub fn forget_last_page(path: &Path) -> io::Result<()> {
    match std::fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

#[cfg(test)]
#[path = "../tests/web_view__last_page.rs"]
mod tests;
