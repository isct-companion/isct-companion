//! Downloaded files as they lie on disk: which viewer shows one, told by its
//! first bytes where its name does not say (`app_rules::files::viewer`
//! decides), and the files inside a ZIP.

pub mod archive;

pub use app_rules::files::viewer::*;
use std::{fs, io::Read, path::Path};

/// How much of a file is read to tell text from binary.
const SNIFF_BYTES: usize = 1024;

/// [`viewer`] of the file at `path`, reading its first bytes; a file that
/// cannot be read opens in another app.
pub(crate) fn viewer_of_file(path: &Path, name: &str, mime: Option<&str>) -> Viewer {
    let mut head = Vec::with_capacity(SNIFF_BYTES);
    let bytes = fs::File::open(path)
        .and_then(|file| {
            let bytes = file.metadata()?.len();
            file.take(SNIFF_BYTES as u64).read_to_end(&mut head)?;
            Ok(bytes)
        })
        .ok();
    match bytes {
        Some(bytes) => viewer(name, mime, bytes, &head),
        None => Viewer::External,
    }
}

#[cfg(test)]
#[path = "../tests/file_preview.rs"]
mod tests;
