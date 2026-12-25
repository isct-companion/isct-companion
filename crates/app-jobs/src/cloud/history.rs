//! One restore entry per version across providers, newest first.
use super::{
    document,
    state::{CloudHistoryEntry, CloudVersion},
};

pub(super) fn history(versions: &[CloudVersion]) -> Vec<CloudHistoryEntry> {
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
    entries
        .into_iter()
        .take(document::HISTORY_LIMIT)
        .map(|(_, entry)| entry)
        .collect()
}
