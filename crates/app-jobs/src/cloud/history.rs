//! The restore list: the versions the clouds hold, merged into one entry each
//! and thinned by the retention rule.
use super::{
    document,
    state::{CloudHistoryEntry, CloudVersion},
};

/// Merges each version the clouds list into one entry, newest first, and
/// leaves out what `backup::retention` would drop at `now`, so the list
/// already matches what the next upload keeps.
pub(super) fn history(
    versions: &[CloudVersion],
    now: chrono::DateTime<chrono::Utc>,
) -> Vec<CloudHistoryEntry> {
    let saved =
        |version: &CloudVersion| chrono::DateTime::parse_from_rfc3339(&version.saved_at).ok();
    let mut sorted = versions.iter().collect::<Vec<_>>();
    sorted.sort_by_key(|version| std::cmp::Reverse(saved(version)));
    let mut entries: Vec<(&str, CloudHistoryEntry)> = Vec::new();
    for version in sorted {
        let key = if version.version.is_empty() {
            version.id.as_str()
        } else {
            version.version.as_str()
        };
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
                    device: document::device_label(&version.device),
                    providers: vec![version.provider],
                },
            )),
        }
    }
    let expired = app_rules::workspace::retention::expired(
        entries.iter().map(|(_, entry)| entry.saved_at.as_str()),
        now,
    );
    entries
        .into_iter()
        .enumerate()
        .filter(|(index, _)| expired.binary_search(index).is_err())
        .map(|(_, (_, entry))| entry)
        .collect()
}
