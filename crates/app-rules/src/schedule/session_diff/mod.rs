//! Course-scoped reconciliation (y5dxfb, xk9bq6). The sorted list is a
//! projection. Only a user's changes, never that list, enter the replica.
//! No clock, I/O, platform handles, or knowledge of old indices on the read path.
mod edit;
mod resolve;
mod source;
mod stored;

pub use crate::layered::{Difference, Edit, Input, Source};
pub use crate::workspace::fields::Stamp;
pub use edit::{Decision, Form, Record, UserEdits};
pub use resolve::{Agenda, Conflict, Issue, Session};
pub use source::{Availability, Base, Feed};
pub use stored::{check_record, layers, record_content, record_from_row, record_row};

use crate::error::RuleError;
use crate::schedule::occurrence::SessionMark;
use crate::workspace::periods::{clock_for_periods, validate_period_range, TeachingPeriod};
use chrono::{NaiveDate, NaiveTime, Timelike};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

type Checked<T> = Result<T, RuleError>;

/// A teaching-period reference survives changes to a person's clock table.
/// A free-time lesson retains both ends. The date is a Tokyo civil date.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub enum Time {
    Periods([u8; 2]),
    Clock { start: NaiveTime, end: NaiveTime },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Slot {
    pub date: NaiveDate,
    pub time: Time,
}

type Span = (NaiveDate, NaiveTime, NaiveTime);

impl Slot {
    pub(crate) fn validate(self) -> Checked<()> {
        match self.time {
            Time::Periods(pair) => validate_period_range(pair),
            Time::Clock { start, end }
                if start < end
                    && [start, end]
                        .iter()
                        .all(|t| t.second() == 0 && t.nanosecond() == 0) =>
            {
                Ok(())
            }
            _ => {
                Err(RuleError::InvalidInput("Use whole minutes and an end after the start.".into()))
            }
        }
    }

    pub fn span(self, clock: &[TeachingPeriod]) -> Checked<Span> {
        self.validate()?;
        let (start, end) = match self.time {
            Time::Clock { start, end } => (start, end),
            Time::Periods(p) => {
                let (a, b) = clock_for_periods(clock, p)?;
                let parse = |s: &str| {
                    NaiveTime::parse_from_str(s, "%H:%M")
                        .map_err(|_| RuleError::InvalidInput("Invalid teaching clock".into()))
                };
                (parse(a)?, parse(b)?)
            }
        };
        Ok((self.date, start, end))
    }
}

fn overlaps(a: Span, b: Span) -> bool {
    a.0 == b.0 && a.1 < b.2 && b.1 < a.2
}

/// The reference is scoped to a resolved offering (or the person's own
/// course). No ID is allocated for any session. Sorting never changes it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EditRef {
    pub course: String,
    pub original: Slot,
    /// A lesson the person added, rather than a published one.
    #[serde(default)]
    pub added: bool,
}

impl EditRef {
    pub fn target(&self) -> Target {
        Target {
            slot: self.original,
            added: self.added,
        }
    }
}

/// Which lesson of a course a record of the person's changes (slotledger
/// `ftq4h5`): a published one by the slot it was published at, or one the
/// person added, by the slot they added it at. A published lesson and one the
/// person added can share a slot: they are two lessons.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Target {
    pub slot: Slot,
    pub added: bool,
}

impl Target {
    pub(crate) fn published(slot: Slot) -> Self {
        Self { slot, added: false }
    }

    /// A lesson the person added.
    pub(crate) fn own(slot: Slot) -> Self {
        Self { slot, added: true }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Exam {
    pub date: Option<NaiveDate>,
    pub time: Option<Time>,
    pub room: Option<String>,
}

crate::layered::layered_fields! {
    fields {
        room: Option<String> = None, Room, [School, Subscription, Derived];
        mark: SessionMark = SessionMark::Class, Mark, [School, Subscription, Derived];
        title: Option<String> = None, Title, [Subscription, School, Derived];
        exam: Option<Exam> = None, Exam, [School, Subscription, Derived];
    }
    #[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    value Lesson { when: Slot }
    #[derive(Clone, Debug, PartialEq, Eq, Default)]
    published Published;
    #[derive(Clone, Debug, Default)]
    draft Draft {
        pub when: Edit<Slot>,
    }
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Ord, PartialOrd)]
    field Field { When }
    #[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields, default)]
    difference Delta {
        // The lessons on either side when the person made the change: where
        // a review looks for the lesson once it is gone. A lesson the person
        // chose for a change is the record's own target, not a field here.
        #[serde(skip_serializing_if = "Option::is_none")]
        pub(crate) nearby: Option<Neighbours>,
        #[serde(skip_serializing_if = "Option::is_none")]
        pub presence: Option<Difference<bool>>,
        #[serde(skip_serializing_if = "Option::is_none")]
        pub when: Option<Difference<Slot>>,
    }
}

impl Lesson {
    fn display(mut self) -> Self {
        if matches!(self.mark, SessionMark::Exam | SessionMark::Quiz) {
            if let Some(exam) = &self.exam {
                if let Some(date) = exam.date {
                    self.when.date = date;
                }
                if let Some(time) = exam.time {
                    self.when.time = time;
                }
                if let Some(room) = &exam.room {
                    self.room = Some(room.clone());
                }
            }
        }
        self
    }
    pub(crate) fn validate(&self) -> Checked<()> {
        self.when.validate()?;
        if let Some(time) = self.exam.as_ref().and_then(|e| e.time) {
            Slot { date: self.when.date, time }.validate()?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Neighbours {
    pub(crate) before: Option<Slot>,
    pub(crate) after: Option<Slot>,
}

impl Delta {
    /// The merge units of a difference: the lesson's own, then its
    /// published fields.
    pub(crate) fn units() -> impl Iterator<Item = &'static str> {
        ["presence", "when", "nearby"]
            .into_iter()
            .chain(FIELD_UNITS.iter().copied())
    }

    /// Whether this difference holds a value for `unit`.
    pub(crate) fn has_unit(&self, unit: &str) -> bool {
        match unit {
            "presence" => self.presence.is_some(),
            "when" => self.when.is_some(),
            "nearby" => self.nearby.is_some(),
            field => self.has_field(field),
        }
    }

    /// Takes `unit` from `from`, empty there or not.
    pub(crate) fn copy_unit(&mut self, unit: &str, from: &Self) {
        match unit {
            "presence" => self.presence.clone_from(&from.presence),
            "when" => self.when.clone_from(&from.when),
            "nearby" => self.nearby = from.nearby,
            field => self.copy_field(field, from),
        }
    }

    /// The day the lesson `target` shows on with the change: a marked exam's
    /// own, else the one it moves to.
    pub(crate) fn shown_day(&self, target: &Target) -> NaiveDate {
        let moved = self.when.as_ref().map(|when| when.mine.date);
        self.exam_day().or(moved).unwrap_or(target.slot.date)
    }

    /// The day the person's exam has of its own.
    pub(crate) fn exam_day(&self) -> Option<NaiveDate> {
        self.exam.as_ref()?.mine.as_ref()?.date
    }

    /// Whether `other` says the same of `unit`.
    pub(crate) fn agrees_on(&self, unit: &str, other: &Self) -> bool {
        let mut taken = self.clone();
        taken.copy_unit(unit, other);
        taken == *self
    }

    pub(crate) fn active(&self) -> bool {
        self.presence.is_some() || self.when.is_some() || self.fields_changed()
    }
    fn added(&self) -> bool {
        self.presence.as_ref().is_some_and(|d| !d.base && d.mine)
    }
    fn hidden(&self) -> bool {
        self.presence.as_ref().is_some_and(|d| d.base && !d.mine)
    }
    fn apply(&self, mut lesson: Lesson) -> Lesson {
        if let Some(d) = &self.when {
            lesson.when = d.mine;
        }
        self.apply_fields(&mut lesson);
        lesson
    }
}

#[cfg(test)]
#[path = "../../tests/schedule__session_diff.rs"]
mod tests;
