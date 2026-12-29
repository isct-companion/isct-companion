//! The assignment's limits. The token upload checks none of them, and a save
//! drops surplus and oversize files without a word: the submission service
//! refuses such files first, the person's own hand-in is warned.

use super::SubmissionRules;
use serde::Serialize;

/// The assignment's file limits, shown for reference when handing files in.
#[derive(Clone, Debug, Serialize)]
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
    if rules.max_files > 0 && count > rules.max_files as usize {
        return Some(Excess::Files);
    }
    files
        .iter()
        .find(|(_, bytes)| rules.max_file_bytes > 0 && *bytes > rules.max_file_bytes)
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
    let types: Vec<String> = rules
        .file_types
        .iter()
        .flat_map(|entry| entry.split([',', ';', ' ']))
        .map(|entry| entry.trim().to_lowercase())
        .filter(|entry| !entry.is_empty())
        .collect();
    if types.is_empty() || types.iter().any(|entry| entry == "*") {
        return Ok(());
    }
    if types.iter().any(|entry| !entry.starts_with('.')) {
        return Err(Breach::TypeGroups);
    }
    let accepted = |name: &str| {
        let name = name.to_lowercase();
        types
            .iter()
            .any(|extension| name.ends_with(extension.as_str()))
    };
    if files.iter().all(|(name, _)| accepted(name)) {
        Ok(())
    } else {
        Err(Breach::Limit(Limit::FileType))
    }
}
