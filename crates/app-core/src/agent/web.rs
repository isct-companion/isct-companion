use super::registry::{Effect, Tool};
use super::{non_empty, AgentError, Context};
use crate::lifecycle::SchoolSite;
use crate::school_browser::{SchoolBrowserError, WebStatus};
use crate::workspace_changes::WorkspaceChange;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use url::Url;

#[derive(Deserialize, JsonSchema)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(super) enum Destination {
    Lms {},
    Course { course_id: String },
    Assignment { assignment_id: String },
}

/// Keep the school year's path from the read model. Only a Moodle reading page
/// and its numeric id go into the foreground, even if a stored link carries an action.
fn reading_page(raw: Option<&str>, paths: &[&str]) -> Result<Url, AgentError> {
    let mut url = raw
        .and_then(|raw| Url::parse(raw).ok())
        .filter(|url| {
            crate::school_browser::lms_page_path(url).is_some_and(|path| paths.contains(&path))
        })
        .ok_or("No official LMS reading page is available for this item.")?;
    let id = url
        .query_pairs()
        .find(|(key, _)| key == "id")
        .and_then(|(_, value)| value.parse::<u64>().ok())
        .filter(|id| *id > 0)
        .ok_or("The LMS page has no module or course id.")?;
    url.set_query(None);
    url.set_fragment(None);
    url.query_pairs_mut().append_pair("id", &id.to_string());
    Ok(url)
}

fn browser_error(error: SchoolBrowserError) -> AgentError {
    match error {
        SchoolBrowserError::InvalidInput(message) => AgentError::InvalidInput(message),
        _ => AgentError::Unavailable(error.to_string()),
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct OpenArgs {
    target: Destination,
}

pub(super) struct Open;

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Receipt {
    /// Accepted for the foreground Web page. Pass to school_web_status.
    operation_id: u64,
}

impl Tool for Open {
    const NAME: &'static str = "school_web_open";
    const DESCRIPTION: &'static str = "Bring the desktop Web tab to the foreground and open the LMS homepage, a course or an assignment by its app id. The receipt means accepted. Follow it with school_web_status.";
    const EFFECT: Effect = Effect::LocalWrite;
    const OPEN_WORLD: bool = true;
    const READS: &'static [WorkspaceChange] = &[WorkspaceChange::Courses];
    type Args = OpenArgs;
    type Output = Receipt;

    fn run(cx: &Context<'_>, args: OpenArgs) -> Result<Receipt, AgentError> {
        let url = match args.target {
            Destination::Lms {} => Url::parse(SchoolSite::ScienceLms.start_url())
                .map_err(|error| AgentError::Compatibility(error.to_string()))?,
            Destination::Course { course_id } => {
                let (workspace, _) = cx.view()?;
                let raw = crate::schedule::course_lms_page(
                    &workspace,
                    non_empty(&course_id, "courseId")?,
                );
                reading_page(raw.as_deref(), &["course/view.php"])?
            }
            Destination::Assignment { assignment_id } => {
                let (detail, _) = cx
                    .workspaces
                    .detail(non_empty(&assignment_id, "assignmentId")?)?;
                reading_page(
                    detail.source_url.as_deref(),
                    &["mod/assign/view.php", "mod/quiz/view.php"],
                )?
            }
        };
        Ok(Receipt {
            operation_id: cx.browser()?.request_lms(url).map_err(browser_error)?,
        })
    }
}

pub(super) struct Status;

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct StatusArgs {
    /// Omit for the current presenter and its latest operation.
    operation_id: Option<u64>,
}

impl Tool for Status {
    const NAME: &'static str = "school_web_status";
    const DESCRIPTION: &'static str = "Read the foreground school site, cover, operation milestones and native view timings. All atMs share a monotonic app-session clock. View events are observations, not proof of authentication.";
    const EFFECT: Effect = Effect::Read;
    type Args = StatusArgs;
    type Output = WebStatus;

    fn run(cx: &Context<'_>, args: StatusArgs) -> Result<WebStatus, AgentError> {
        cx.browser()?
            .web_status(args.operation_id)
            .map_err(browser_error)
    }
}
