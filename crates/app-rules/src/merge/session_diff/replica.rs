//! Transport for the pure rules. The store supplies the write time and the
//! expected preview. No external lesson list is ever serialized.
use super::*;
use crate::merge::edit_history::{self, Restored};
use chrono::{DateTime, FixedOffset};
use serde_json::Value;

const KIND: &str = "session_diff";
const FORMAT: u8 = 1;
/// The merge units of a row: the lesson's own, then its published fields.
fn units() -> Vec<&'static str> {
    ["when", "presence", "binding", "nearby"]
        .into_iter()
        .chain(FIELD_UNITS.iter().copied())
        .collect()
}

#[derive(Clone, Debug)]
pub struct Write<'a> {
    pub at: DateTime<FixedOffset>,
    pub device: &'a str,
}

#[derive(Clone, Debug)]
pub struct Replica {
    pub(super) course: String,
    pub(super) rows: BTreeMap<Slot, Value>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    format: u8,
    course: String,
    rows: Vec<(Slot, Value)>,
}

fn invalid() -> RuleError {
    RuleError::corrupt("Invalid session diff or write history")
}

pub(super) fn read(row: &Value) -> Checked<Delta> {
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
    for name in ["rev", "updatedAt", "updatedBy", "history"] {
        payload.remove(name);
    }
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
    Ok(d)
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
        let mut user = UserEdits::empty(&self.course);
        for (&key, row) in &self.rows {
            key.validate()?;
            let d = read(row)?;
            if d.active() {
                user.changes.insert(key, d);
            }
        }
        Ok(user)
    }

    /// A local change after a published edit writes clear stamps. A pair of
    /// inverse drafts that never reached commit need no row at all.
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
        let mut result = self.clone();
        for &key in current
            .changes
            .keys()
            .chain(next.changes.keys())
            .collect::<BTreeSet<_>>()
        {
            if current.changes.get(&key) == next.changes.get(&key) {
                continue;
            }
            let old = self.rows.get(&key);
            let mut row =
                serde_json::to_value(next.changes.get(&key).cloned().unwrap_or_default())?;
            row["rev"] = (old.and_then(|v| v["rev"].as_u64()).unwrap_or_default() + 1).into();
            row["updatedAt"] = write.at.to_rfc3339().into();
            row["updatedBy"] = write.device.into();
            edit_history::record(KIND, old, &mut row, &Restored::default());
            read(&row)?;
            result.rows.insert(key, row);
        }
        Ok(result)
    }

    pub fn merge(&self, remote: &Self) -> Checked<Self> {
        if self.course != remote.course {
            return Err(RuleError::conflict("Different offering"));
        }
        let mut result = self.clone();
        for (&key, b) in &remote.rows {
            let value = match self.rows.get(&key) {
                Some(a) => edit_history::merge(KIND, a, b),
                None => b.clone(),
            };
            result.rows.insert(key, value);
        }
        result.edits()?;
        Ok(result)
    }

    pub fn encode(&self) -> Checked<Vec<u8>> {
        Ok(serde_json::to_vec(&Snapshot {
            format: FORMAT,
            course: self.course.clone(),
            rows: self.rows.iter().map(|(&k, v)| (k, v.clone())).collect(),
        })?)
    }

    /// One current format only. Old documents enter through migration.
    pub fn decode(input: &[u8]) -> Checked<Self> {
        let doc: Snapshot = serde_json::from_slice(input)?;
        if doc.format != FORMAT {
            return Err(RuleError::compatibility("Unsupported session diff format"));
        }
        let mut result = Self::empty(&doc.course)?;
        for (slot, row) in doc.rows {
            if result.rows.insert(slot, row).is_some() {
                return Err(invalid());
            }
        }
        result.edits()?;
        Ok(result)
    }
}
