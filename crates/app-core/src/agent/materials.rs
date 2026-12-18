//! The tool that gets a course file: from the course folder when it is there,
//! else from the LMS with the app's own session, kept like any file the
//! person opens.
use super::dto::{pick_all, wire_name, FolderFile};
use super::registry::{Effect, Tool};
use super::{non_empty, runtime, AgentError, Context};
use crate::course_materials::{Material, MaterialError, MaterialFailure};
use crate::storage::LocalFile;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

impl From<MaterialError> for AgentError {
    fn from(error: MaterialError) -> Self {
        match error {
            MaterialError::Input(message) => Self::InvalidInput(message),
            MaterialError::Storage(message) | MaterialError::Denied(message) => {
                Self::Storage(message)
            }
        }
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct OpenArgs {
    /// A course's `id` in `courses`; its folder keeps the file.
    course_id: String,
    /// The `url` of an item in `course_content`, of a folder's or a ZIP's file
    /// in an earlier answer, or of an assignment's attachment.
    url: String,
    /// Download it even over the size limit the person set for automatic
    /// downloads (20 MB unless they changed it).
    #[serde(default)]
    large: bool,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
enum State {
    /// The file is on this computer, at `path`.
    Ready,
    /// A ZIP on this computer, with its `files`.
    Archive,
    /// An LMS folder with its `files`.
    Folder,
    /// Over the limit: nothing was downloaded. Ask again with `large`.
    TooLarge,
    /// A web page at `url`, not a file.
    Page,
    /// Nothing was downloaded; `reason` says why.
    Failed,
}

#[derive(Serialize, JsonSchema)]
pub(super) struct OpenAnswer {
    state: State,
    /// Absolute.
    #[serde(skip_serializing_if = "Option::is_none")]
    path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    bytes: Option<u64>,
    /// The text of a text file that is not too long.
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<String>,
    /// What a folder or a ZIP holds; open one by its url.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    files: Vec<FolderFile>,
    #[serde(skip_serializing_if = "Option::is_none")]
    url: Option<String>,
    /// login (the person has to sign in in the app), network, timeout,
    /// cancelled, denied (the course folder refused the file), unresolved or
    /// invalid (the LMS has no such file).
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
}

impl OpenAnswer {
    fn new(state: State) -> Self {
        Self {
            state,
            path: None,
            name: None,
            bytes: None,
            text: None,
            files: Vec::new(),
            url: None,
            reason: None,
        }
    }

    fn file(state: State, file: LocalFile) -> Self {
        Self {
            path: Some(file.path),
            name: Some(file.name),
            bytes: Some(file.bytes),
            text: file.text,
            ..Self::new(state)
        }
    }

    fn failed(reason: MaterialFailure) -> Self {
        Self {
            reason: Some(wire_name(&reason)),
            ..Self::new(State::Failed)
        }
    }
}

/// The name and address of each file, as tools name a folder's.
fn listed<T: Serialize>(files: &[T]) -> Result<Vec<FolderFile>, AgentError> {
    pick_all(&files.iter().map(|file| json!(file)).collect::<Vec<_>>())
}

pub(super) struct MaterialsOpen;

impl Tool for MaterialsOpen {
    const NAME: &'static str = "materials_open";
    const DESCRIPTION: &'static str = "Get a course file: its path on this computer, downloaded from the LMS first when it is not there yet. An LMS folder or a ZIP answers with its files, each opened by its own url. If a large download outlasts the call, call again: it goes on, and the file is kept.";
    const EFFECT: Effect = Effect::Read;
    const OPEN_WORLD: bool = true;
    type Args = OpenArgs;
    type Output = OpenAnswer;

    fn run(cx: &Context<'_>, args: OpenArgs) -> Result<OpenAnswer, AgentError> {
        let course = non_empty(&args.course_id, "courseId")?.to_owned();
        let url = non_empty(&args.url, "url")?.to_owned();
        let materials = cx.files.materials()?;
        let limit = (!args.large).then(|| materials.automatic_download_limit());
        let opened = runtime()?.block_on(materials.open(course, url, true, true, limit))?;
        Ok(match opened {
            Material::Ready { file, .. } => OpenAnswer::file(State::Ready, file),
            Material::Archive { file, files, .. } => OpenAnswer {
                files: listed(&files)?,
                ..OpenAnswer::file(State::Archive, file)
            },
            Material::Folder { files, .. } => OpenAnswer {
                files: listed(&files)?,
                ..OpenAnswer::new(State::Folder)
            },
            Material::TooLarge { bytes, .. } => OpenAnswer {
                bytes: Some(bytes),
                ..OpenAnswer::new(State::TooLarge)
            },
            Material::Page { url, .. } | Material::External { url } => OpenAnswer {
                url: Some(url),
                ..OpenAnswer::new(State::Page)
            },
            Material::Failed { reason, .. } => OpenAnswer::failed(reason),
            // Asked to download, Core never answers that the file is missing.
            Material::Missing { .. } => OpenAnswer::failed(MaterialFailure::Unresolved),
        })
    }
}
