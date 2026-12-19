//! What the tools made from Core's operations on the course folder answer:
//! the fields of each operation's answer that reach a client
//! (`registry::in_folder`).
use super::dto::FolderFile;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Default, Deserialize, Serialize, JsonSchema)]
#[serde(default)]
pub(super) struct Note {
    id: String,
    /// Its first line.
    name: String,
    /// `section-` and the `sectionId` of its lesson.
    section: String,
    bytes: u64,
    /// Markdown.
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<String>,
}

#[derive(Serialize, JsonSchema)]
pub(super) struct Notes {
    notes: Vec<Note>,
}

impl From<Vec<Note>> for Notes {
    fn from(notes: Vec<Note>) -> Self {
        Self { notes }
    }
}

#[derive(Default, Deserialize, Serialize, JsonSchema)]
#[serde(default)]
pub(super) struct Opened {
    /// ready (the file is on this computer), archive (a ZIP on this computer,
    /// with its `files`), folder (an LMS folder, with its `files`), missing
    /// (not on this computer, and `download` was false), tooLarge (over the
    /// limit and not downloaded: ask again with `large`), page (a school page,
    /// not a file), external (a page outside the school) or failed (`reason`
    /// says why).
    state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    file: Option<File>,
    /// What a folder or a ZIP holds; open one with its url as `source`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    files: Vec<FolderFile>,
    /// The size of a file over the limit.
    #[serde(skip_serializing_if = "Option::is_none")]
    bytes: Option<u64>,
    /// The address of a page.
    #[serde(skip_serializing_if = "Option::is_none")]
    url: Option<String>,
    /// login (the person has to sign in in the app), network, timeout,
    /// cancelled, denied (the course folder refused the file), unresolved or
    /// invalid (the LMS has no such file).
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
}

#[derive(Default, Deserialize, Serialize, JsonSchema)]
#[serde(default)]
struct File {
    /// Absolute.
    path: String,
    name: String,
    bytes: u64,
    /// The text of a text file that is not too long.
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<String>,
}
