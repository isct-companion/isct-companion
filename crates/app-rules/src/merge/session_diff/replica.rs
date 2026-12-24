//! Transport for the pure rules. The store supplies the write time and the
//! expected preview. No external lesson list is ever serialized.
use super::*;
use crate::merge::edit_history::{self, Restored};
use chrono::{DateTime, FixedOffset};
use serde_json::Value;

const KIND: &str = "session_diff";
const FORMAT: u8 = 1;
/// The merge units of a row: the lesson it changes, then the difference.
fn units() -> Vec<&'static str> {
    std::iter::once("target").chain(Delta::units()).collect()
}

/// A save: when and on which device, and the ids the store gives the
/// records the save creates, in the order the preview numbered them.
#[derive(Clone, Debug)]
pub struct Write<'a> {
    pub at: DateTime<FixedOffset>,
    pub device: &'a str,
    pub new_ids: &'a [String],
}

/// The person's records of one course, by id (slotledger `ftq4h5`).
#[derive(Clone, Debug)]
pub struct Replica {
    pub(super) course: String,
    pub(super) rows: BTreeMap<String, Value>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    format: u8,
    course: String,
    rows: Vec<(String, Value)>,
}

fn invalid() -> RuleError {
    RuleError::corrupt("Invalid session diff or write history")
}

pub(super) fn read(row: &Value) -> Checked<(Target, Delta)> {
    let mut payload = row.as_object().cloned().ok_or_else(invalid)?;
    if !edit_history::valid_units(row, &units())
        || row["updatedBy"]
            .as_str()
            .is_none_or(|s| s.trim().is_empty())
        || row["updatedAt"]
            .as_str()
            .is_none_or(|s| DateTime::parse_from_rfc3339(s).is_err())
    {
        return Err(invalid());
    }
    for name in ["rev", "updatedAt", "updatedBy", "history", "deletedAt"] {
        payload.remove(name);
    }
    let target: Target = serde_json::from_value(payload.remove("target").ok_or_else(invalid)?)?;
    target.slot.validate()?;
    let d: Delta = serde_json::from_value(Value::Object(payload.clone()))?;
    if serde_json::to_value(&d)? != Value::Object(payload) {
        return Err(invalid());
    }
    if let Some(slot) = d.binding {
        slot.validate()?;
    }
    if let Some(n) = d.nearby {
        for slot in [n.before, n.after].into_iter().flatten() {
            slot.validate()?;
        }
    }
    if let Some(when) = &d.when {
        when.base.validate()?;
        when.mine.validate()?;
    }
    if let Some(exam) = &d.exam {
        for value in [&exam.base, &exam.mine].into_iter().flatten() {
            if let Some(time) = value.time {
                Slot {
                    date: NaiveDate::MIN,
                    time,
                }
                .validate()?;
            }
        }
    }
    if d.presence.as_ref().is_some_and(|p| p.mine == p.base) {
        return Err(invalid());
    }
    Ok((target, d))
}

impl Replica {
    pub fn empty(course: &str) -> Checked<Self> {
        if course.trim().is_empty() {
            return Err(invalid());
        }
        Ok(Self {
            course: course.into(),
            rows: BTreeMap::new(),
        })
    }
    pub fn edits(&self) -> Checked<UserEdits> {
        let stamp = |(ms, rev, device): edit_history::WrittenAt| Stamp(ms, rev, device);
        let mut records = BTreeMap::new();
        for (id, row) in &self.rows {
            let (written, at, deleted) = edit_history::written(KIND, row);
            if deleted {
                continue;
            }
            let (target, delta) = read(row)?;
            records.insert(
                id.clone(),
                Record {
                    target,
                    delta,
                    at: stamp(at),
                    written: written
                        .into_iter()
                        .map(|(unit, at)| (unit, stamp(at)))
                        .collect(),
                },
            );
        }
        Ok(UserEdits::from_records(&self.course, records))
    }

    /// Writes the records `next` changed against `expected`, the layer the
    /// preview was made from: a changed record under its id, a new one
    /// under the next of `write.new_ids`, and one that went as deleted.
    pub fn commit(
        &self,
        expected: &UserEdits,
        next: &UserEdits,
        write: Write<'_>,
    ) -> Checked<Self> {
        let current = self.edits()?;
        if current != *expected || next.course != self.course {
            return Err(RuleError::conflict("Rebuild the preview before saving"));
        }
        if write.device.trim().is_empty() {
            return Err(invalid());
        }
        let content = |record: Option<&Record>| record.map(|r| (r.target, r.delta.clone()));
        let mut fresh = write.new_ids.iter();
        let mut result = self.clone();
        for id in current
            .records
            .keys()
            .chain(next.records.keys())
            .collect::<BTreeSet<_>>()
        {
            let before = content(current.records.get(id));
            let after = content(next.records.get(id));
            if before == after {
                continue;
            }
            let (key, old) = match self.rows.get(id) {
                Some(old) => (id.clone(), Some(old)),
                None => (fresh.next().ok_or_else(invalid)?.clone(), None),
            };
            let mut row = match &after {
                Some((target, delta)) => {
                    let mut row = serde_json::to_value(delta)?;
                    row["target"] = serde_json::to_value(target)?;
                    row
                }
                None => {
                    let mut row = old.cloned().ok_or_else(invalid)?;
                    row["deletedAt"] = write.at.to_rfc3339().into();
                    row
                }
            };
            row["rev"] = (old.and_then(|v| v["rev"].as_u64()).unwrap_or_default() + 1).into();
            row["updatedAt"] = write.at.to_rfc3339().into();
            row["updatedBy"] = write.device.into();
            edit_history::record(KIND, old, &mut row, &Restored::default());
            if after.is_some() {
                read(&row)?;
            }
            result.rows.insert(key, row);
        }
        Ok(result)
    }

    pub fn merge(&self, remote: &Self) -> Checked<Self> {
        if self.course != remote.course {
            return Err(RuleError::conflict("Different offering"));
        }
        let mut result = self.clone();
        for (key, b) in &remote.rows {
            let value = match self.rows.get(key) {
                Some(a) => edit_history::merge(KIND, a, b),
                None => b.clone(),
            };
            result.rows.insert(key.clone(), value);
        }
        result.edits()?;
        Ok(result)
    }

    pub fn encode(&self) -> Checked<Vec<u8>> {
        Ok(serde_json::to_vec(&Snapshot {
            format: FORMAT,
            course: self.course.clone(),
            rows: self
                .rows
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
        })?)
    }

    /// One current format only. Old documents enter through migration.
    pub fn decode(input: &[u8]) -> Checked<Self> {
        let doc: Snapshot = serde_json::from_slice(input)?;
        if doc.format != FORMAT {
            return Err(RuleError::compatibility("Unsupported session diff format"));
        }
        let mut result = Self::empty(&doc.course)?;
        for (id, row) in doc.rows {
            if id.trim().is_empty() || result.rows.insert(id, row).is_some() {
                return Err(invalid());
            }
        }
        result.edits()?;
        Ok(result)
    }
}
