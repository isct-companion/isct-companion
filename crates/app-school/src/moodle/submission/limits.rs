//! The assignment's limits. The token upload checks none of them, and a save
//! drops surplus and oversize files without a word: the submission service
//! refuses such files first, the person's own hand-in is warned.

use super::SubmissionRules;
use serde::{Deserialize, Serialize};

/// The assignment's file limits, shown for reference when handing files in.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct HandInLimits {
    /// 0 when the assignment sets none.
    pub max_files: u32,
    /// Per file; 0 when the assignment sets none.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub max_file_bytes: u64,
    /// `filetypeslist` entries; empty accepts any.
    pub file_types: Vec<String>,
}

impl From<&SubmissionRules> for HandInLimits {
    fn from(rules: &SubmissionRules) -> Self {
        Self {
            max_files: rules.max_files,
            max_file_bytes: rules.max_file_bytes,
            file_types: rules.file_types.clone(),
        }
    }
}

/// What the assignment may not take of the files about to go to its draft.
/// Only a warning: the LMS decides.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct HandInIssues {
    pub too_many: bool,
    /// Names of the files over the size limit.
    pub too_large: Vec<String>,
    /// Names of the files of a type the assignment does not accept.
    pub wrong_type: Vec<String>,
}

impl HandInLimits {
    /// Checks `files`, each a name and its size where known.
    pub fn issues(&self, files: &[(String, Option<u64>)]) -> HandInIssues {
        let extensions = accepted_extensions(&self.file_types);
        let names = |over: &dyn Fn(&str, Option<u64>) -> bool| {
            files
                .iter()
                .filter(|(name, bytes)| over(name, *bytes))
                .map(|(name, _)| name.clone())
                .collect()
        };

        HandInIssues {
            too_many: is_over_count(files.len(), self.max_files),
            too_large: names(&|_, bytes| {
                bytes.is_some_and(|bytes| is_over_size(bytes, self.max_file_bytes))
            }),
            wrong_type: names(&|name, _| {
                extensions
                    .as_ref()
                    .is_some_and(|extensions| !has_extension(name, extensions))
            }),
        }
    }
}

fn is_over_count(count: usize, max: u32) -> bool {
    max > 0 && count > max as usize
}

fn is_over_size(bytes: u64, max: u64) -> bool {
    max > 0 && bytes > max
}

/// The extensions `filetypeslist` accepts, empty for any; `None` when it names
/// type groups (`document`, `image`), which only the LMS can resolve.
fn accepted_extensions(file_types: &[String]) -> Option<Vec<String>> {
    let types: Vec<String> = file_types
        .iter()
        .flat_map(|entry| entry.split([',', ';', ' ']))
        .map(|entry| entry.trim().to_lowercase())
        .filter(|entry| !entry.is_empty())
        .collect();
    if types.iter().any(|entry| entry == "*") {
        return Some(Vec::new());
    }
    types
        .iter()
        .all(|entry| entry.starts_with('.'))
        .then_some(types)
}

fn has_extension(name: &str, extensions: &[String]) -> bool {
    let name = name.to_lowercase();
    extensions.is_empty()
        || extensions
            .iter()
            .any(|extension| name.ends_with(extension.as_str()))
}

/// The count or size limit the files are over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Excess<'a> {
    Files,
    /// The first file over the size limit.
    FileSize(&'a str),
}

/// Checks `count` files in the submission, of which `files` (name and size)
/// are new, against the assignment's count and per-file size.
pub fn excess<'a>(
    count: usize,
    files: &[(&'a str, u64)],
    rules: &SubmissionRules,
) -> Option<Excess<'a>> {
    if is_over_count(count, rules.max_files) {
        return Some(Excess::Files);
    }
    files
        .iter()
        .find(|(_, bytes)| is_over_size(*bytes, rules.max_file_bytes))
        .map(|(name, _)| Excess::FileSize(name))
}

/// A limit of the assignment the files exceed.
#[cfg(feature = "agent")]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Limit {
    Files,
    FileSize,
    FileType,
    /// A name the LMS would store under another name, so the write could
    /// never be read back as applied.
    FileName,
}

#[cfg(feature = "agent")]
impl Limit {
    pub fn name(self) -> &'static str {
        match self {
            Self::Files => "files",
            Self::FileSize => "file-size",
            Self::FileType => "file-type",
            Self::FileName => "file-name",
        }
    }
}

/// Why `within_limits` did not pass the files.
#[cfg(feature = "agent")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Breach {
    Limit(Limit),
    /// The assignment names file type groups (`document`, `image`), which
    /// only the LMS can resolve, so the types cannot be checked here.
    TypeGroups,
}

/// Checks `files`, each a name and a size, against the assignment's count,
/// per-file size, accepted extensions and Moodle's file-name rule.
#[cfg(feature = "agent")]
pub fn within_limits(files: &[(&str, u64)], rules: &SubmissionRules) -> Result<(), Breach> {
    match excess(files.len(), files, rules) {
        Some(Excess::Files) => return Err(Breach::Limit(Limit::Files)),
        Some(Excess::FileSize(_)) => return Err(Breach::Limit(Limit::FileSize)),
        None => {}
    }
    // Moodle's `PARAM_FILE` drops these characters from an uploaded name.
    let kept = |name: &str| {
        name != "."
            && name != ".."
            && !name
                .chars()
                .any(|character| character.is_control() || "&<>\"`|':\\/".contains(character))
    };
    if !files.iter().all(|(name, _)| kept(name)) {
        return Err(Breach::Limit(Limit::FileName));
    }
    let extensions = accepted_extensions(&rules.file_types).ok_or(Breach::TypeGroups)?;
    if files
        .iter()
        .all(|(name, _)| has_extension(name, &extensions))
    {
        Ok(())
    } else {
        Err(Breach::Limit(Limit::FileType))
    }
}
