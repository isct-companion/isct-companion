//! Recovery follows dependencies, including edits made after a clock correction.
use super::*;
use automerge::ChangeMetadata;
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

/// The states of the document that can be restored, latest first: one for each
/// run of edits a device made in one go.
pub fn recovery_points(doc: &mut AutoCommit, now: DateTime<Utc>) -> Result<Vec<Point>, RuleError> {
    let names = records_at(doc, DEVICES, now)?;
    let changes = doc.get_changes_meta(&[]);
    let order = causal_order(&changes);
    let mut runs = edit_runs(&order);
    // The latest run is what the document holds now.
    runs.pop();
    let dates: Vec<_> = runs.iter().rev().map(|run| time(run.at)).collect();
    let dropped = expired(dates.iter().map(String::as_str), now);

    let mut heads = BTreeSet::new();
    let mut points = Vec::new();
    let mut next = 0;
    let count = runs.len();
    for (i, run) in runs.into_iter().enumerate() {
        if dropped.binary_search(&(count - 1 - i)).is_ok() {
            continue;
        }
        let Some(at) = DateTime::from_timestamp_millis(run.at) else {
            continue;
        };
        for change in &order[next..run.end] {
            for dep in &change.deps {
                heads.remove(dep);
            }
            heads.insert(change.hash);
        }
        next = run.end;
        let name = names.get(run.by).and_then(|row| row.0.get("name"));
        let name = name.and_then(|edit| edit.value.as_str());
        points.push(Point {
            at,
            device: name.unwrap_or(run.by).to_owned(),
            heads: heads.iter().copied().collect(),
        });
    }
    points.reverse();
    Ok(points)
}

/// Who made a change and how, by its message.
fn origin_of<'a>(change: &'a ChangeMetadata<'_>) -> Option<(Origin, &'a str)> {
    change.message.as_deref().map(Origin::of)
}

/// The changes with each after those it depends on. Only independent changes can
/// trade places by time. Conversion is one initial state.
fn causal_order<'a, 'd>(changes: &'a [ChangeMetadata<'d>]) -> Vec<&'a ChangeMetadata<'d>> {
    let mut children = HashMap::<ChangeHash, Vec<usize>>::new();
    for (i, change) in changes.iter().enumerate() {
        for dep in &change.deps {
            children.entry(*dep).or_default().push(i);
        }
    }
    let place = |i: usize| {
        let change = &changes[i];
        let edit = origin_of(change).is_some_and(|(origin, _)| origin != Origin::Converted);
        (edit, change.timestamp, change.hash, i)
    };
    let mut pending: Vec<_> = changes.iter().map(|change| change.deps.len()).collect();
    let first = (0..changes.len()).filter(|&i| pending[i] == 0);
    let mut ready: BTreeSet<_> = first.map(place).collect();

    let mut order = Vec::with_capacity(changes.len());
    while let Some((_, _, hash, i)) = ready.pop_first() {
        for &child in children.get(&hash).into_iter().flatten() {
            pending[child] -= 1;
            if pending[child] == 0 {
                ready.insert(place(child));
            }
        }
        order.push(&changes[i]);
    }
    order
}

/// Edits that are one recovery point: how many changes had come with the last of
/// them, and when and on which device that was made.
struct Run<'a> {
    end: usize,
    at: i64,
    by: &'a str,
}

fn edit_runs<'a>(order: &[&'a ChangeMetadata<'_>]) -> Vec<Run<'a>> {
    let mut runs = Vec::<Run>::new();
    let mut opened = None;
    for (index, change) in order.iter().enumerate() {
        let Some((origin, by)) = origin_of(change) else {
            continue;
        };
        let at = change.timestamp;
        let run = Run { end: index + 1, at, by };
        if origin == Origin::Converted {
            if at > 0 {
                runs.clear();
                runs.push(run);
            }
            continue;
        }
        let same =
            opened.is_some_and(|start| (0..POINT_WINDOW_MS).contains(&at.saturating_sub(start)));
        if same && origin != Origin::Restore && runs.last().is_some_and(|last| last.at <= at) {
            runs.pop();
        } else {
            opened = Some(at);
        }
        runs.push(run);
    }
    runs
}

pub fn state_at(doc: &mut AutoCommit, heads: &[ChangeHash]) -> Result<AutoCommit, RuleError> {
    Ok(doc.fork_at(heads)?)
}
