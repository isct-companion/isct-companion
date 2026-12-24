//! Course-scoped reconciliation (y5dxfb, xk9bq6). The sorted list is a
//! projection. Only a user's changes, never that list, enter the replica.
//! No clock, I/O, platform handles, or knowledge of old indices on the read path.
mod edit;
pub mod migration;
mod replica;
mod resolve;
mod source;

pub use edit::{Decision, Draft, Edit, Form, UserEdits};
pub use replica::{Replica, Write};
pub use resolve::{Agenda, Conflict, Issue, Session};
pub use source::{Availability, Base, Feed, Published, Source};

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
    fn validate(self) -> Checked<()> {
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
            _ => Err(RuleError::InvalidInput(
                "Use whole minutes and an end after the start.".into(),
            )),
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
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Exam {
    pub date: Option<NaiveDate>,
    pub time: Option<Time>,
    pub room: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lesson {
    pub when: Slot,
    pub room: Option<String>,
    pub mark: SessionMark,
    pub title: Option<String>,
    pub exam: Option<Exam>,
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
    fn validate(&self) -> Checked<()> {
        self.when.validate()?;
        if let Some(time) = self.exam.as_ref().and_then(|e| e.time) {
            Slot {
                date: self.when.date,
                time,
            }
            .validate()?;
        }
        Ok(())
    }

    fn empty(when: Slot) -> Self {
        Self {
            when,
            room: None,
            mark: SessionMark::Class,
            title: None,
            exam: None,
        }
    }
}

/// Missing means this source makes no assertion. Value(None) deliberately
/// empties an optional field and blocks a lower-priority value.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Input<T> {
    #[default]
    Missing,
    Value(T),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Ord, PartialOrd)]
pub enum Field {
    When,
    Room,
    Mark,
    Title,
    Exam,
}

/// 'base' and 'mine' are one merge unit. A missing Difference means follow
/// the source, including changes that happen after the form closes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Difference<T> {
    pub base: T,
    pub mine: T,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Neighbours {
    before: Option<Slot>,
    after: Option<Slot>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub struct Delta {
    // These are separate merge units. Learning a new neighbour on a second
    // device must never overwrite a binding explicitly chosen on the first.
    #[serde(skip_serializing_if = "Option::is_none")]
    binding: Option<Slot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    nearby: Option<Neighbours>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub presence: Option<Difference<bool>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub when: Option<Difference<Slot>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub room: Option<Difference<Option<String>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mark: Option<Difference<SessionMark>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<Difference<Option<String>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exam: Option<Difference<Option<Exam>>>,
}
impl Delta {
    fn active(&self) -> bool {
        self.presence.is_some()
            || self.when.is_some()
            || self.room.is_some()
            || self.mark.is_some()
            || self.title.is_some()
            || self.exam.is_some()
    }
    fn bound(&self, origin: Slot) -> Slot {
        self.binding.unwrap_or(origin)
    }
    fn added(&self) -> bool {
        self.presence.as_ref().is_some_and(|d| !d.base && d.mine)
    }
    fn hidden(&self) -> bool {
        self.presence.as_ref().is_some_and(|d| d.base && !d.mine)
    }
    fn apply(&self, mut lesson: Lesson) -> Lesson {
        if let Some(d) = &self.room {
            lesson.room.clone_from(&d.mine);
        }
        if let Some(d) = &self.mark {
            lesson.mark = d.mine;
        }
        if let Some(d) = &self.title {
            lesson.title.clone_from(&d.mine);
        }
        if let Some(d) = &self.when {
            lesson.when = d.mine;
        }
        if let Some(d) = &self.exam {
            lesson.exam.clone_from(&d.mine);
        }
        lesson
    }
}

#[cfg(test)]
#[path = "../../tests/merge__session_diff.rs"]
mod tests;
