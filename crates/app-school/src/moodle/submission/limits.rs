//! The assignment's limits a file upload is checked against before it goes
//! out. The token upload checks none of them, and a save drops a file over
//! the size limit without a word, so both writers refuse first.

use super::SubmissionRules;
use serde::Serialize;

/// A limit of the assignment the files exceed.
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

/// A limit the files exceed, and the first file over it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Exceeded {
    pub limit: Limit,
    /// `None` for the count, which no one file exceeds.
    pub file: Option<String>,
}

/// Why `within_limits` did not pass the files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Breach {
    Limit(Exceeded),
    /// The assignment names file type groups (`document`, `image`), which
    /// only the LMS can resolve, so the types cannot be checked here.
    TypeGroups,
}

/// Checks `files`, each a name and a size, against the assignment's count,
/// per-file size, accepted extensions and Moodle's file-name rule.
pub fn within_limits(files: &[(&str, u64)], rules: &SubmissionRules) -> Result<(), Breach> {
    let exceeded = |limit, file: Option<&str>| {
        Err(Breach::Limit(Exceeded {
            limit,
            file: file.map(str::to_string),
        }))
    };
    if rules.max_files > 0 && files.len() > rules.max_files as usize {
        return exceeded(Limit::Files, None);
    }
    if let Some((name, _)) = files
        .iter()
        .find(|(_, bytes)| rules.max_file_bytes > 0 && *bytes > rules.max_file_bytes)
    {
        return exceeded(Limit::FileSize, Some(name));
    }
    // Moodle's `PARAM_FILE` drops these characters from an uploaded name.
    let kept = |name: &str| {
        name != "."
            && name != ".."
            && !name
                .chars()
                .any(|character| character.is_control() || "&<>\"`|':\\/".contains(character))
    };
    if let Some((name, _)) = files.iter().find(|(name, _)| !kept(name)) {
        return exceeded(Limit::FileName, Some(name));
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
    match files.iter().find(|(name, _)| !accepted(name)) {
        Some((name, _)) => exceeded(Limit::FileType, Some(name)),
        None => Ok(()),
    }
}
