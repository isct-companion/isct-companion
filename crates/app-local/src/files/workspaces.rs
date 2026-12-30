//! Desktop assignment workspace storage, archive and cleanup rules shared
//! by the app and the MCP tools.

use super::{
    file_preview::archive::is_junk,
    storage::{self, child_directories, StorageError},
};
use app_infra::files;
use app_rules::{
    error::{Coded, ErrorCode as C},
    views::course_detail::CourseKey,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Read},
    path::{Component, Path, PathBuf},
    time::{Duration, SystemTime},
};

const META: &str = ".workspace.json";
pub const SUBMIT_DIR: &str = "submit";
const BRIEF: &str = "ASSIGNMENT.md";
const MAX_UNPACK_BYTES: u64 = 4 * 1024 * 1024 * 1024;
const MAX_ENTRIES: usize = 50_000;
const STALE_AFTER: Duration = Duration::from_secs(30 * 24 * 60 * 60);

#[derive(Debug, thiserror::Error)]
pub enum WorkspaceError {
    #[error("{0}")]
    Input(String),
    #[error("{0}")]
    Storage(String),
    #[error("{0}")]
    Denied(String),
    #[error("{0}")]
    Archive(String),
    /// The folder was removed outside the app, for example in Finder.
    #[error("The workspace folder no longer exists")]
    Missing,
}

/// Why files cannot be handed in, beside the workspace's own failures.
#[derive(Debug, thiserror::Error)]
pub enum HandInError {
    #[error(transparent)]
    Workspace(#[from] WorkspaceError),
    #[error("This assignment is no longer available for draft upload.")]
    Unavailable,
    #[error("Only files can be handed in.")]
    FilesOnly,
    #[error("The submit folder is empty")]
    Empty,
    #[error("Use ZIP to upload folders.")]
    NeedsZip,
}

impl From<StorageError> for WorkspaceError {
    fn from(error: StorageError) -> Self {
        match error {
            StorageError::Input(message) => Self::Input(message),
            StorageError::Storage(message) => Self::Storage(message),
            StorageError::Denied(message) => Self::Denied(message),
        }
    }
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Meta {
    assignment: String,
    title: String,
    #[serde(default)]
    zip: bool,
    #[serde(default)]
    zip_name: String,
}

#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(rename = "AssignmentWorkspace"))]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceInfo {
    pub path: String,
    pub name: String,
    /// Names directly inside `submit/`.
    pub submit_files: Vec<String>,
    pub zip: bool,
    pub zip_name: String,
}

pub struct PreparedUpload {
    pub info: WorkspaceInfo,
    /// Each file's path and the name it goes up under; none is read here.
    pub files: Vec<(PathBuf, String)>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Attachment {
    pub path: String,
    pub name: String,
}

#[derive(Clone)]
pub struct Workspaces {
    root: PathBuf,
}

impl Workspaces {
    pub fn root(&self) -> &Path {
        &self.root
    }
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    pub fn find(
        &self,
        course: &CourseKey,
        assignment: &str,
    ) -> Result<Option<WorkspaceInfo>, WorkspaceError> {
        let parent = self.workspaces_dir(course)?;
        find(&parent, assignment)
    }

    /// Creates a workspace once. Existing files are never overwritten.
    pub fn create(
        &self,
        course: &CourseKey,
        assignment: String,
        title: String,
        brief: String,
        attachments: Vec<Attachment>,
    ) -> Result<WorkspaceInfo, WorkspaceError> {
        let parent = self.workspaces_dir(course)?;
        if let Some(workspace) = find(&parent, &assignment)? {
            return Ok(workspace);
        }
        let sources = attachments
            .into_iter()
            .map(|attachment| {
                Ok((
                    storage::stored_file(&self.root, &attachment.path)?,
                    safe_name(&attachment.name, "attachment"),
                ))
            })
            .collect::<Result<Vec<_>, WorkspaceError>>()?;
        let base = safe_name(&title, "Assignment");
        let dir = reserve_workspace(&parent, &base)?;
        let meta = Meta {
            assignment,
            title,
            zip: false,
            zip_name: String::new(),
        };
        let result = (|| {
            fs::create_dir_all(dir.join(SUBMIT_DIR))?;
            write_meta(&dir, &meta)?;
            fs::write(dir.join(BRIEF), brief)?;
            for (source, name) in sources {
                if name.to_ascii_lowercase().ends_with(".zip") {
                    let stem = Path::new(&name)
                        .file_stem()
                        .unwrap_or_default()
                        .to_string_lossy();
                    unpack(&source, &dir, &stem)?;
                } else {
                    let target = dir.join(name);
                    if !target.try_exists()? {
                        fs::copy(source, target)?;
                    }
                }
            }
            Ok::<(), WorkspaceError>(())
        })();
        if let Err(error) = result {
            let _ = fs::remove_dir_all(&dir);
            return Err(error);
        }
        let meta = read_meta(&dir)?
            .ok_or_else(|| WorkspaceError::Storage("Workspace metadata is missing".into()))?;
        info(&dir, &meta)
    }

    /// Validates a shell-provided workspace path before any native opener use.
    pub fn workspace_path(&self, path: &str) -> Result<PathBuf, WorkspaceError> {
        self.workspace_dir(path).map(|(path, _)| path)
    }

    pub fn set_submission(
        &self,
        path: &str,
        zip: bool,
        zip_name: &str,
    ) -> Result<WorkspaceInfo, WorkspaceError> {
        let (dir, mut meta) = self.workspace_dir(path)?;
        meta.zip = zip;
        meta.zip_name = zip_file_name(zip_name, &dir);
        let current = info(&dir, &meta)?;
        write_meta(&dir, &meta)?;
        Ok(current)
    }

    /// Copies `added` into `submit/`, over any of the same name.
    pub fn add_files(
        &self,
        path: &str,
        added: &[PathBuf],
    ) -> Result<WorkspaceInfo, WorkspaceError> {
        let (dir, meta) = self.workspace_dir(path)?;
        let submit = files::canonical(&dir.join(SUBMIT_DIR))?;
        for file in added {
            let name = file
                .file_name()
                .ok_or_else(|| WorkspaceError::Input("The file has no name.".into()))?;
            let target = submit.join(name);
            // Copying a file over itself would empty it.
            if files::canonical(file)? != target {
                fs::copy(file, target)?;
            }
        }
        info(&dir, &meta)
    }

    /// Name and size of what `prepare_upload` would send: the files, or one
    /// ZIP, whose size is only known once it is packed.
    pub fn planned_upload(&self, path: &str) -> Result<Vec<(String, Option<u64>)>, WorkspaceError> {
        let (dir, meta) = self.workspace_dir(path)?;
        let info = info(&dir, &meta)?;
        if info.submit_files.is_empty() {
            return Ok(Vec::new());
        }
        if info.zip {
            return Ok(vec![(info.zip_name, None)]);
        }

        let submit = dir.join(SUBMIT_DIR);
        let mut planned = Vec::new();
        for name in info.submit_files {
            let entry = fs::symlink_metadata(submit.join(&name))?;
            // A folder only goes up in a ZIP; `prepare_upload` says so.
            if entry.is_file() {
                planned.push((name, Some(entry.len())));
            }
        }
        Ok(planned)
    }

    /// The files explicitly placed in this assignment's submission area, or
    /// their ZIP.
    pub fn prepare_upload(
        &self,
        path: &str,
        assignment: &str,
    ) -> Result<PreparedUpload, HandInError> {
        let (dir, meta) = self.workspace_dir(path)?;
        if meta.assignment != assignment {
            return Err(WorkspaceError::Input(
                "This workspace belongs to a different assignment.".into(),
            )
            .into());
        }
        let info = info(&dir, &meta)?;
        if info.submit_files.is_empty() {
            return Err(HandInError::Empty);
        }
        let submit = dir.join(SUBMIT_DIR);
        let paths = if meta.zip {
            let output = dir.join(&info.zip_name);
            pack(&submit, &output)?;
            vec![output]
        } else {
            info.submit_files
                .iter()
                .map(|name| submit.join(name))
                .collect()
        };
        let mut files = Vec::new();
        for path in paths {
            if fs::symlink_metadata(&path)
                .map_err(WorkspaceError::from)?
                .is_dir()
            {
                return Err(HandInError::NeedsZip);
            }
            let path = storage::stored_file(&self.root, &path.to_string_lossy())
                .map_err(WorkspaceError::from)?;
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .ok_or_else(|| WorkspaceError::Input("Invalid submission file name.".into()))?
                .to_owned();
            files.push((path, name));
        }
        Ok(PreparedUpload { info, files })
    }

    /// Deleting a folder that is already gone succeeds.
    pub fn delete(&self, path: &str) -> Result<(), WorkspaceError> {
        let dir = match self.workspace_dir(path) {
            Ok((dir, _)) => dir,
            Err(WorkspaceError::Missing) => return Ok(()),
            Err(error) => return Err(error),
        };
        fs::remove_dir_all(dir).map_err(WorkspaceError::from)
    }

    /// Removes workspaces with nothing changed for a month. Invalid folders,
    /// symlinks and trees too large to scan are retained.
    pub fn clean(&self) -> Result<usize, WorkspaceError> {
        let tree = storage::workspace_root(&self.root);
        if !tree.try_exists()? {
            return Ok(0);
        }
        let tree = files::canonical(&tree)?;
        let now = SystemTime::now();
        let mut removed = 0;
        for term in child_directories(&tree)? {
            for course in child_directories(&term)? {
                for workspace in child_directories(&course)? {
                    if !matches!(read_meta(&workspace), Ok(Some(_))) {
                        continue;
                    }
                    let stale = last_change(&workspace)
                        .and_then(|time| now.duration_since(time).ok())
                        .is_some_and(|age| age >= STALE_AFTER);
                    if stale && fs::remove_dir_all(&workspace).is_ok() {
                        removed += 1;
                    }
                }
            }
        }
        Ok(removed)
    }

    fn workspaces_dir(&self, course: &CourseKey) -> Result<PathBuf, WorkspaceError> {
        storage::storage_dir(&storage::workspace_root(&self.root), &[&course.term, &course.course])
            .map_err(WorkspaceError::from)
    }

    fn workspace_dir(&self, path: &str) -> Result<(PathBuf, Meta), WorkspaceError> {
        let root = files::canonical(&storage::workspace_root(&self.root)).map_err(lookup_error)?;
        let raw = files::plain(Path::new(path));
        let relative = raw.strip_prefix(&root).map_err(|_| not_workspace())?;
        let mut checked = root.clone();
        for component in relative.components() {
            let Component::Normal(component) = component else {
                return Err(not_workspace());
            };
            checked.push(component);
            if fs::symlink_metadata(&checked)
                .map_err(lookup_error)?
                .file_type()
                .is_symlink()
            {
                return Err(not_workspace());
            }
        }
        let dir = files::canonical(raw).map_err(lookup_error)?;
        let inside = dir
            .strip_prefix(&root)
            .ok()
            .map(|rest| rest.components().count());
        // `<term>/<course>/<assignment>` inside the workspace tree.
        if inside != Some(3) {
            return Err(not_workspace());
        }
        let meta = read_meta(&dir)?.ok_or_else(not_workspace)?;
        Ok((dir, meta))
    }
}

fn read_meta(dir: &Path) -> Result<Option<Meta>, WorkspaceError> {
    match fs::read(dir.join(META)) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes).ok()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn write_meta(dir: &Path, meta: &Meta) -> Result<(), WorkspaceError> {
    let json = serde_json::to_vec_pretty(meta)
        .map_err(|error| WorkspaceError::Storage(error.to_string()))?;
    app_infra::files::durable_replace(&dir.join(META), &json).map_err(WorkspaceError::from)
}

fn info(dir: &Path, meta: &Meta) -> Result<WorkspaceInfo, WorkspaceError> {
    let submit = dir.join(SUBMIT_DIR);
    if !fs::symlink_metadata(&submit)?.is_dir() {
        return Err(not_workspace());
    }
    let mut submit_files = Vec::new();
    for entry in fs::read_dir(submit)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if !is_junk(&name) && !entry.file_type()?.is_symlink() {
            submit_files.push(name);
        }
    }
    submit_files.sort();
    Ok(WorkspaceInfo {
        path: dir.to_string_lossy().into_owned(),
        name: dir
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        submit_files,
        zip: meta.zip,
        zip_name: if meta.zip_name.is_empty() {
            default_zip_name(dir)
        } else {
            meta.zip_name.clone()
        },
    })
}

/// One file of `submit/`, with what an agent needs to tell versions apart.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SubmitFile {
    pub name: String,
    /// `None` for a folder, which is handed in only as ZIP.
    pub bytes: Option<u64>,
    pub sha256: Option<String>,
}

pub fn digest(path: &Path, name: &str) -> Result<SubmitFile, WorkspaceError> {
    let kind = fs::symlink_metadata(path)?;
    if !kind.is_file() {
        return Ok(SubmitFile {
            name: name.into(),
            bytes: None,
            sha256: None,
        });
    }
    let mut hasher = Sha256::new();
    let mut file = fs::File::open(path)?;
    let mut buffer = vec![0; 64 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(SubmitFile {
        name: name.into(),
        bytes: Some(kind.len()),
        sha256: Some(data_encoding::HEXLOWER.encode(&hasher.finalize())),
    })
}

fn default_zip_name(dir: &Path) -> String {
    format!("{}.zip", dir.file_name().unwrap_or_default().to_string_lossy())
}

fn safe_name(raw: &str, fallback: &str) -> String {
    let name: String = raw
        .chars()
        .map(|character| {
            if character.is_control() || "/\\:*?\"<>|".contains(character) {
                '_'
            } else {
                character
            }
        })
        .take(80)
        .collect();
    let name = name
        .trim()
        .trim_end_matches(['.', ' '])
        .trim_start_matches('.');
    if name.is_empty() {
        fallback.into()
    } else {
        name.into()
    }
}

fn zip_file_name(raw: &str, dir: &Path) -> String {
    let name = safe_name(raw, "");
    if name.is_empty() {
        default_zip_name(dir)
    } else if name.to_ascii_lowercase().ends_with(".zip") {
        name
    } else {
        format!("{name}.zip")
    }
}

fn find(dir: &Path, assignment: &str) -> Result<Option<WorkspaceInfo>, WorkspaceError> {
    for path in child_directories(dir)? {
        if let Some(meta) = read_meta(&path)?.filter(|meta| meta.assignment == assignment) {
            return info(&path, &meta).map(Some);
        }
    }
    Ok(None)
}

fn reserve_workspace(parent: &Path, base: &str) -> Result<PathBuf, WorkspaceError> {
    for index in 1..=u32::MAX {
        let path = if index == 1 {
            parent.join(base)
        } else {
            parent.join(format!("{base} ({index})"))
        };
        match fs::create_dir(&path) {
            Ok(()) => return Ok(path),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error.into()),
        }
    }
    Err(WorkspaceError::Storage(
        "No unused assignment workspace name is available".into(),
    ))
}

fn unpack(archive: &Path, dir: &Path, stem: &str) -> Result<(), WorkspaceError> {
    let file = fs::File::open(archive)?;
    let mut zip = zip::ZipArchive::new(file)?;
    if zip.len() > MAX_ENTRIES {
        return Err(WorkspaceError::Archive("The archive has too many entries".into()));
    }
    let mut entries = Vec::new();
    for index in 0..zip.len() {
        let entry = zip.by_index(index)?;
        let Some(name) = entry.enclosed_name() else {
            continue;
        };
        let junk = name
            .components()
            .any(|component| matches!(component, Component::Normal(part) if is_junk(&part.to_string_lossy())));
        if !junk && !entry.is_symlink() {
            entries.push((index, name, entry.is_dir()));
        }
    }
    let top: Vec<_> = entries
        .iter()
        .filter_map(|(_, name, _)| name.components().next())
        .collect();
    let single_folder = top
        .first()
        .is_some_and(|first| top.iter().all(|component| component == first))
        && entries
            .iter()
            .any(|(_, name, _)| name.components().count() > 1);
    let target = if single_folder {
        dir.to_path_buf()
    } else {
        dir.join(safe_name(stem, "attachment"))
    };
    let mut total = 0_u64;
    for (index, name, is_dir) in entries {
        let path = target.join(name);
        if is_dir {
            fs::create_dir_all(path)?;
            continue;
        }
        if path.try_exists()? {
            continue;
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut entry = zip.by_index(index)?;
        let mut output = fs::File::create(&path)?;
        let budget = MAX_UNPACK_BYTES.saturating_sub(total);
        let written = io::copy(&mut (&mut entry).take(budget + 1), &mut output)?;
        total = total.saturating_add(written);
        if written > budget {
            return Err(WorkspaceError::Archive("The archive is too large to unpack".into()));
        }
        #[cfg(unix)]
        if let Some(mode) = entry.unix_mode() {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(path, fs::Permissions::from_mode(mode & 0o755));
        }
    }
    Ok(())
}

fn pack(source: &Path, output: &Path) -> Result<(), WorkspaceError> {
    use std::io::Write;
    let partial = output.with_extension("zip.partial");
    let result = (|| {
        let file = fs::File::create(&partial)?;
        let mut zip = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .large_file(true);
        let mut pending = vec![source.to_path_buf()];
        let mut count = 0;
        while let Some(dir) = pending.pop() {
            let mut children = fs::read_dir(&dir)?.collect::<io::Result<Vec<_>>>()?;
            children.sort_by_key(|entry| entry.file_name());
            for entry in children {
                let path = entry.path();
                let name = entry.file_name().to_string_lossy().into_owned();
                let kind = entry.file_type()?;
                if is_junk(&name) || kind.is_symlink() {
                    continue;
                }
                count += 1;
                if count > MAX_ENTRIES {
                    return Err(WorkspaceError::Archive(
                        "The submit folder has too many files".into(),
                    ));
                }
                let relative = path
                    .strip_prefix(source)
                    .map_err(|error| WorkspaceError::Storage(error.to_string()))?
                    .components()
                    .map(|component| component.as_os_str().to_string_lossy())
                    .collect::<Vec<_>>()
                    .join("/");
                if kind.is_dir() {
                    zip.add_directory(relative, options)?;
                    pending.push(path);
                } else {
                    zip.start_file(relative, options)?;
                    io::copy(&mut fs::File::open(path)?, &mut zip)?;
                }
            }
        }
        zip.finish()?.flush()?;
        fs::rename(&partial, output).map_err(WorkspaceError::from)
    })();
    if result.is_err() {
        let _ = fs::remove_file(partial);
    }
    result
}

// An incomplete scan cannot prove the workspace has been idle.
fn last_change(dir: &Path) -> Option<SystemTime> {
    let mut newest = dir.metadata().ok()?.modified().ok()?;
    let mut pending = vec![dir.to_path_buf()];
    let mut seen = 0;
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(dir).ok()? {
            seen += 1;
            if seen > MAX_ENTRIES {
                return None;
            }
            let entry = entry.ok()?;
            let metadata = entry.metadata().ok()?;
            newest = newest.max(metadata.modified().ok()?);
            if metadata.is_dir() && !metadata.file_type().is_symlink() {
                pending.push(entry.path());
            }
        }
    }
    Some(newest)
}

fn not_workspace() -> WorkspaceError {
    WorkspaceError::Input("Folder is not an assignment workspace".into())
}

/// A workspace path that no longer resolves was deleted behind the app.
fn lookup_error(error: io::Error) -> WorkspaceError {
    if error.kind() == io::ErrorKind::NotFound {
        WorkspaceError::Missing
    } else {
        error.into()
    }
}

impl From<io::Error> for WorkspaceError {
    fn from(error: io::Error) -> Self {
        StorageError::from(error).into()
    }
}

impl From<zip::result::ZipError> for WorkspaceError {
    fn from(error: zip::result::ZipError) -> Self {
        match error {
            zip::result::ZipError::Io(error) => error.into(),
            _ => Self::Archive(error.to_string()),
        }
    }
}

impl Coded for WorkspaceError {
    fn code(&self) -> C {
        match self {
            Self::Input(_) => C::InvalidInput,
            Self::Storage(_) | Self::Archive(_) => C::Storage,
            Self::Denied(_) => C::WriteDenied,
            Self::Missing => C::WorkspaceFolderMissing,
        }
    }
}

impl Coded for HandInError {
    fn code(&self) -> C {
        match self {
            Self::Workspace(e) => e.code(),
            Self::Unavailable => C::HandInUnavailable,
            Self::FilesOnly => C::HandInFilesOnly,
            Self::Empty => C::HandInEmpty,
            Self::NeedsZip => C::HandInNeedsZip,
        }
    }
}

#[cfg(test)]
#[path = "../tests/workspaces.rs"]
mod tests;
