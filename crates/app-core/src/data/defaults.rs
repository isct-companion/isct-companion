use super::*;
use app_rules::workspace::dates::japan_today;
use app_rules::workspace::initial::initial_workspace_value;

pub(super) fn now() -> String {
    crate::clock::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

pub(super) fn empty_workspace() -> Value {
    initial_workspace_value(
        japan_today(crate::clock::now()),
        &Uuid::new_v4().to_string(),
        &now(),
    )
}
