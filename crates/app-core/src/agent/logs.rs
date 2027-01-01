//! The tool that answers the app's own diagnostic log.
use super::registry::{Effect, Tool};
use super::{AgentError, Context};
use app_infra::diagnostics::{snapshot_page, LogSnapshot};
use schemars::JsonSchema;
use serde::Deserialize;

const MAX_LIMIT: usize = 100;

fn default_limit() -> usize {
    50
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct LogArgs {
    /// Return entries after this session's cursor. Omit to read the latest
    /// entries, or pass 0 to start at the oldest retained entry.
    after: Option<u64>,
    /// Maximum number of entries to return.
    #[serde(default = "default_limit")]
    #[schemars(range(min = 1, max = MAX_LIMIT))]
    limit: usize,
}

pub(super) struct ApplicationLogs;

impl Tool for ApplicationLogs {
    const NAME: &'static str = "application_logs";
    const DESCRIPTION: &'static str =
        "Read a page of redacted diagnostic logs from the current desktop app session.";
    const EFFECT: Effect = Effect::Read;
    type Args = LogArgs;
    type Output = LogSnapshot;

    fn run(_: &Context<'_>, args: LogArgs) -> Result<LogSnapshot, AgentError> {
        if !(1..=MAX_LIMIT).contains(&args.limit) {
            return Err(format!("limit must be between 1 and {MAX_LIMIT}").into());
        }
        Ok(snapshot_page(args.after, args.limit)?)
    }
}
