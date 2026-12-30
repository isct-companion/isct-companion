//! The restore list: the recovery points of each cloud's copy, one entry per
//! point across clouds, newest first.
use super::{
    document,
    state::{CloudHistoryEntry, CloudProvider, CloudVersion},
    CloudSyncError,
};
use app_rules::merge::document::recovery_points;
use automerge::AutoCommit;
use chrono::SecondsFormat;

/// The recovery points of the copy `provider` keeps.
pub(super) fn versions(
    provider: CloudProvider,
    copy: &mut AutoCommit,
) -> Result<Vec<CloudVersion>, CloudSyncError> {
    let points = recovery_points(copy, app_infra::clock::now()).map_err(document::unreadable)?;
    let listed = points.into_iter().map(|point| {
        let saved_at = point.at.to_rfc3339_opts(SecondsFormat::Millis, true);
        CloudVersion {
            id: format!("{}@{}", document::provider_key(provider), point.id()),
            provider,
            saved_at,
            device: point.device,
        }
    });
    Ok(listed.collect())
}

/// The recovery point a version's id names.
pub(super) fn recovery_point(id: &str) -> Option<&str> {
    let key = id.split_once('@')?.1;
    key.parse::<automerge::ChangeHash>().ok().map(|_| key)
}

pub(super) fn history(versions: &[CloudVersion]) -> Vec<CloudHistoryEntry> {
    let saved =
        |version: &CloudVersion| chrono::DateTime::parse_from_rfc3339(&version.saved_at).ok();
    let mut sorted = versions.iter().collect::<Vec<_>>();
    sorted.sort_by_key(|version| std::cmp::Reverse(saved(version)));
    let mut entries: Vec<(&str, CloudHistoryEntry)> = Vec::new();
    for version in sorted {
        let key = recovery_point(&version.id).unwrap_or(&version.saved_at);
        match entries.iter_mut().find(|(seen, _)| *seen == key) {
            Some((_, entry)) => {
                if !entry.providers.contains(&version.provider) {
                    entry.providers.push(version.provider);
                }
            }
            None => entries.push((
                key,
                CloudHistoryEntry {
                    id: version.id.clone(),
                    saved_at: version.saved_at.clone(),
                    device: version.device.clone(),
                    providers: vec![version.provider],
                },
            )),
        }
    }
    entries.into_iter().map(|(_, entry)| entry).collect()
}
