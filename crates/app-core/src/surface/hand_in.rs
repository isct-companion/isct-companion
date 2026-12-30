//! Handing an assignment in: files for its LMS draft page and, on the desktop,
//! its workspace folder.

pub use crate::assignments::hand_in::prepare_assignment_submission;
#[cfg(feature = "desktop-workspaces")]
pub use crate::assignments::hand_in::prepare_workspace_submission;
#[cfg(feature = "desktop-workspaces")]
pub use crate::assignments::workspaces::{CreatedWorkspace, HandInView};
#[cfg(feature = "desktop-workspaces")]
pub use app_local::files::workspaces::{WorkspaceError, WorkspaceInfo, Workspaces};
pub use app_school::browser::{DraftUpload, SubmissionError, SubmissionMessages};
pub use app_school::moodle::submission::{HandInIssues, HandInLimits};
