//! Assignment commands, attachment downloads and draft preparation.
use crate::{
    course_files::CourseFiles,
    course_materials::{course_folder, CourseKey, Material},
    hand_in::{assignment_detail_in, draft_page},
    schedule::{AssignmentDetail, HandInAvailability},
};
use app_local::files::workspaces::digest;
pub use app_local::files::workspaces::{
    Attachment, HandInError, PreparedUpload, WorkspaceError, WorkspaceInfo, Workspaces,
};
pub(crate) use app_local::files::workspaces::{SubmitFile, SUBMIT_DIR};
#[allow(
    unused_imports,
    reason = "Keep the old path until the parallel crate moves land"
)]
pub(crate) use app_rules::files::submission::{
    SubmissionFile, MAX_SUBMISSION_BYTES, MAX_SUBMISSION_FILES,
};
use serde::Serialize;
use std::path::Path;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HandInView {
    pub workspace: Option<WorkspaceInfo>,
    pub hand_in: HandInAvailability,
}

impl HandInView {
    fn of(workspace: Option<WorkspaceInfo>, availability: HandInAvailability) -> Self {
        let hand_in = match availability {
            HandInAvailability::PrepareDraft if workspace.is_none() => HandInAvailability::OpenLms,
            availability => availability,
        };
        Self { workspace, hand_in }
    }
}

/// Assignment workspaces for the desktop shell and its MCP tools: one
/// `ASSIGNMENT.md`, the attachment downloads, and the course storage root
/// as Core last selected it, fixed for the whole of each operation.
#[derive(Clone)]
pub struct AssignmentWorkspaces {
    files: CourseFiles,
}

/// An attachment `create` could not save into the new workspace.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MissingAttachment {
    pub name: String,
    pub reason: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatedWorkspace {
    pub workspace: WorkspaceInfo,
    /// Listed in `ASSIGNMENT.md` as not downloaded; creating again does not
    /// fetch them, opening them in the app does.
    pub(crate) missing: Vec<MissingAttachment>,
}

impl AssignmentWorkspaces {
    pub(crate) fn new(files: CourseFiles) -> Self {
        Self { files }
    }

    pub fn at(&self) -> Result<Workspaces, WorkspaceError> {
        Ok(Workspaces::new(self.files.root()?))
    }

    /// The assignment as its page shows it, with its course's title.
    pub fn detail(&self, assignment: &str) -> Result<(AssignmentDetail, String), WorkspaceError> {
        let (workspace, detail) = assignment_detail_in(self.files.store(), assignment)
            .map_err(|error| WorkspaceError::Storage(error.to_string()))?;
        let detail =
            detail.ok_or_else(|| WorkspaceError::Input("The assignment was not found.".into()))?;
        let course = workspace
            .get("courses")
            .and_then(serde_json::Value::as_array)
            .into_iter()
            .flatten()
            .find(|row| {
                row.get("id").and_then(serde_json::Value::as_str) == Some(&detail.course_id)
            })
            .and_then(|row| row.get("title").and_then(serde_json::Value::as_str))
            .unwrap_or_default()
            .to_string();
        Ok((detail, course))
    }

    /// The assignment's LMS module as its stored row names it, for the
    /// submission service to read and write the LMS with.
    #[cfg(feature = "agent")]
    pub(crate) fn lms_module(
        &self,
        assignment: &str,
    ) -> Result<crate::submissions::LmsModule, WorkspaceError> {
        let workspace = self
            .files
            .store()
            .load_fields(&["assignments"])
            .map_err(|error| WorkspaceError::Storage(error.to_string()))?;
        let row = crate::schedule::visible_by_id(&workspace, "assignments", assignment)
            .ok_or_else(|| WorkspaceError::Input("The assignment was not found.".into()))?;
        let cmid = row
            .get("lmsCmid")
            .and_then(serde_json::Value::as_u64)
            .ok_or_else(|| {
                WorkspaceError::Input("This assignment is not an LMS assignment.".into())
            })?;
        Ok(crate::submissions::LmsModule {
            cmid,
            course: row.get("lmsCourseId").and_then(serde_json::Value::as_u64),
        })
    }

    /// The folder of an assignment's course (`course_folder`). An assignment
    /// or course the school no longer lists keeps its folder until it is
    /// deleted, so its workspace stays reachable.
    fn course_folder_of(&self, assignment: &str) -> Result<Option<CourseKey>, WorkspaceError> {
        let workspace = self
            .files
            .store()
            .load_fields(&["assignments"])
            .map_err(|error| WorkspaceError::Storage(error.to_string()))?;
        Ok(crate::schedule::array(&workspace, "assignments")
            .iter()
            .find(|row| {
                crate::schedule::not_deleted(row)
                    && crate::schedule::text(row, "id") == Some(assignment)
            })
            .and_then(|row| crate::schedule::text(row, "courseId"))
            .and_then(|course| course_folder(self.files.store(), course)))
    }

    fn known_folder(&self, assignment: &str) -> Result<CourseKey, WorkspaceError> {
        self.course_folder_of(assignment)?.ok_or_else(|| {
            WorkspaceError::Input("This assignment's course folder is not known yet.".into())
        })
    }

    pub fn find(&self, assignment: &str) -> Result<Option<WorkspaceInfo>, WorkspaceError> {
        match self.course_folder_of(assignment)? {
            Some(course) => self.at()?.find(&course, assignment),
            None => Ok(None),
        }
    }

    /// The workspace and main action for one assignment.
    pub fn hand_in(&self, assignment: &str) -> Result<HandInView, WorkspaceError> {
        let (detail, _) = self.detail(assignment)?;
        Ok(HandInView::of(
            self.find(assignment)?,
            detail.hand_in_availability,
        ))
    }

    /// Resolve eligibility and the LMS destination from the current store before
    /// preparing the files. The browser still verifies the remote draft area.
    pub fn prepare_draft(
        &self,
        assignment: &str,
        workspace_path: Option<&str>,
    ) -> Result<(String, PreparedUpload), HandInError> {
        let (detail, _) = self.detail(assignment)?;
        let page = draft_page(&detail).ok_or(HandInError::Unavailable)?;
        let workspaces = self.at()?;
        let workspace;
        let path = match workspace_path {
            Some(path) => path,
            None => {
                workspace = self.find(assignment)?.ok_or(HandInError::Empty)?;
                &workspace.path
            }
        };
        Ok((page, workspaces.prepare_upload(path, assignment)?))
    }

    /// Creates the assignment's workspace once: downloads its attachments
    /// into the course folder, copies them in and writes `ASSIGNMENT.md`.
    /// An attachment that cannot be fetched is listed, not fatal.
    pub async fn create(&self, assignment: &str) -> Result<CreatedWorkspace, WorkspaceError> {
        let workspaces = self.at()?;
        let (detail, course_title) = self.detail(assignment)?;
        let course = self.known_folder(assignment)?;
        if let Some(workspace) = workspaces.find(&course, assignment)? {
            return Ok(CreatedWorkspace {
                workspace,
                missing: Vec::new(),
            });
        }
        let materials = self.files.materials_at(workspaces.root().to_owned());
        let mut saved = Vec::new();
        let mut missing = Vec::new();
        for attachment in &detail.attachments {
            let reason = match materials
                .open(
                    detail.course_id.clone(),
                    attachment.url.clone(),
                    true,
                    false,
                    None,
                )
                .await
            {
                // A ZIP opens as `Archive` so readers can browse it; the
                // workspace copies the downloaded archive itself.
                Ok(Material::Ready { file, .. } | Material::Archive { file, .. }) => {
                    saved.push(Attachment {
                        path: file.path,
                        name: attachment.name.clone(),
                    });
                    continue;
                }
                Ok(Material::Failed { reason, .. }) => format!("{reason:?}").to_lowercase(),
                Ok(Material::TooLarge { .. }) => "too large".into(),
                Ok(_) => "not a file".into(),
                Err(error) => error.to_string(),
            };
            missing.push(MissingAttachment {
                name: attachment.name.clone(),
                reason,
            });
        }
        let text = brief(&detail, &course_title, &missing);
        let workspace = workspaces.create(&course, assignment.into(), detail.title, text, saved)?;
        Ok(CreatedWorkspace { workspace, missing })
    }

    /// `submit/` with each file's size and digest; `None` without a workspace.
    pub(crate) fn status(
        &self,
        assignment: &str,
    ) -> Result<Option<(WorkspaceInfo, Vec<SubmitFile>)>, WorkspaceError> {
        let Some(workspace) = self.find(assignment)? else {
            return Ok(None);
        };
        let submit = Path::new(&workspace.path).join(SUBMIT_DIR);
        let files = workspace
            .submit_files
            .iter()
            .map(|name| digest(&submit.join(name), name))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Some((workspace, files)))
    }
}

/// `ASSIGNMENT.md`: what an editor or AI agent opened on the folder needs to
/// know. The description comes from the LMS page as plain text; the
/// attachments are those copied in, plus any listed in `missing`.
pub(crate) fn brief(
    detail: &AssignmentDetail,
    course: &str,
    missing: &[MissingAttachment],
) -> String {
    let due = detail.due_at.as_deref().map(|due| {
        chrono::DateTime::parse_from_rfc3339(due)
            .ok()
            .and_then(|due| {
                chrono::FixedOffset::east_opt(9 * 3600).map(|jst| {
                    due.with_timezone(&jst)
                        .format("%Y-%m-%d %H:%M JST")
                        .to_string()
                })
            })
            .unwrap_or_else(|| due.to_string())
    });
    let facts = [
        (!course.is_empty()).then(|| format!("- Course: {course}")),
        due.map(|due| format!("- Due: {due}")),
        detail
            .source_url
            .as_ref()
            .map(|url| format!("- LMS: {url}")),
        Some("- Hand in: put the files to submit in `submit/`".into()),
    ];
    let description = match crate::html_text::plain_text(&detail.body_html) {
        text if text.is_empty() => crate::html_text::plain_text(&detail.details),
        text => text,
    };
    let attachments = detail
        .attachments
        .iter()
        .map(|attachment| {
            match missing
                .iter()
                .find(|missing| missing.name == attachment.name)
            {
                Some(missing) => {
                    format!("- {} (not downloaded: {})", attachment.name, missing.reason)
                }
                None => format!("- {}", attachment.name),
            }
        })
        .collect::<Vec<_>>();
    let sections = [
        format!("# {}", detail.title),
        facts.into_iter().flatten().collect::<Vec<_>>().join("\n"),
        description,
        if attachments.is_empty() {
            String::new()
        } else {
            format!("## Attachments\n\n{}", attachments.join("\n"))
        },
    ];
    sections
        .into_iter()
        .filter(|section| !section.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
        + "\n"
}

#[cfg(test)]
#[path = "tests/workspaces.rs"]
mod tests;
