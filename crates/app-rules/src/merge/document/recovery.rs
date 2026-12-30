//! Recovery follows dependencies, including edits made after a clock correction.
use super::*;
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq)]
pub struct Point {
    pub at: DateTime<Utc>,
    pub device: String,
    pub heads: Vec<ChangeHash>,
}

impl Point {
    pub fn id(&self) -> String {
        heads_version(self.heads.clone())
    }
}

/// Only independent changes can trade places by time. Conversion is one initial state.
pub fn recovery_points(doc: &mut AutoCommit, now: DateTime<Utc>) -> Result<Vec<Point>, RuleError> {
    let names = records_at(doc, DEVICES, now)?;
    let changes = doc.get_changes_meta(&[]);
    let mut pending = Vec::with_capacity(changes.len());
    let mut children = HashMap::<ChangeHash, Vec<usize>>::new();
    let mut ready = BTreeSet::new();
    let label = |i: usize| changes[i].message.as_deref().map(Origin::of);
    let key = |i: usize| {
        let change = &changes[i];
        let edit = label(i).is_some_and(|(origin, _)| origin != Origin::Converted);
        (edit, change.timestamp, change.hash, i)
    };
    for (i, change) in changes.iter().enumerate() {
        pending.push(change.deps.len());
        if change.deps.is_empty() {
            ready.insert(key(i));
        }
        for dep in &change.deps {
            children.entry(*dep).or_default().push(i);
        }
    }
    let mut order = Vec::with_capacity(changes.len());
    let mut runs: Vec<(usize, i64, &str)> = Vec::new();
    let mut opened = None;
    while let Some((_, at, hash, i)) = ready.pop_first() {
        for &child in children.get(&hash).into_iter().flatten() {
            pending[child] -= 1;
            if pending[child] == 0 {
                ready.insert(key(child));
            }
        }
        order.push(i);
        let Some((origin, by)) = label(i) else {
            continue;
        };
        let entry = (order.len(), at, by);
        if origin == Origin::Converted {
            if at > 0 {
                runs.clear();
                runs.push(entry);
            }
            continue;
        }
        let same =
            opened.is_some_and(|start| (0..POINT_WINDOW_MS).contains(&at.saturating_sub(start)));
        if same && origin != Origin::Restore && runs.last().is_some_and(|last| last.1 <= at) {
            runs.pop();
        } else {
            opened = Some(at);
        }
        runs.push(entry);
    }
    runs.pop();
    let dates: Vec<_> = runs.iter().rev().map(|(_, at, _)| time(*at)).collect();
    let drop_indices = expired(dates.iter().map(String::as_str), now);
    let mut heads = BTreeSet::new();
    let mut points = Vec::new();
    let mut next = 0;
    let count = runs.len();
    for (i, (end, ms, by)) in runs.into_iter().enumerate() {
        if drop_indices.binary_search(&(count - 1 - i)).is_ok() {
            continue;
        }
        let Some(at) = DateTime::from_timestamp_millis(ms) else {
            continue;
        };
        for &index in &order[next..end] {
            let change = &changes[index];
            for dep in &change.deps {
                heads.remove(dep);
            }
            heads.insert(change.hash);
        }
        next = end;
        let name = names
            .get(by)
            .and_then(|row| row.0.get("name"))
            .and_then(|edit| edit.value.as_str());
        points.push(Point {
            at,
            device: name.unwrap_or(by).to_owned(),
            heads: heads.iter().copied().collect(),
        });
    }
    points.reverse();
    Ok(points)
}

pub fn state_at(doc: &mut AutoCommit, heads: &[ChangeHash]) -> Result<AutoCommit, RuleError> {
    Ok(doc.fork_at(heads)?)
}
