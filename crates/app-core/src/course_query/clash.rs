//! What adding a catalog course does to the timetable. The finder's rows and
//! the write both ask `Timetable`, so they cannot disagree.
use super::Addition;
use crate::schedule::{
    alternation, array, canonical_clock, clock_for_periods, meeting_clock, scheduled_courses,
    teaching_periods, text_or_empty as text, visible, ScheduleError, TeachingPeriod,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
#[cfg(feature = "ts")]
use ts_rs::TS;

/// Periods `from` to `to` of one weekday, every week.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct WeeklySlot {
    pub day: u8,
    pub from: u8,
    pub to: u8,
}

impl WeeklySlot {
    pub(super) fn meets(&self, from: u64, to: u64) -> bool {
        u64::from(self.from) <= to && from <= u64::from(self.to)
    }
}

pub(super) fn slots_overlap(one: &[WeeklySlot], other: &[WeeklySlot]) -> bool {
    one.iter().any(|a| {
        other
            .iter()
            .any(|b| a.day == b.day && a.meets(b.from.into(), b.to.into()))
    })
}

fn small(value: &Value) -> Option<u8> {
    value.as_u64().and_then(|value| u8::try_from(value).ok())
}

/// The weekly classes of a catalog offering.
pub(super) fn offering_slots(offering: &Value) -> Vec<WeeklySlot> {
    array(offering, "schedule")
        .iter()
        .filter(|entry| text(entry, "kind") == "weekly")
        .filter_map(|entry| {
            let [from, to] = array(entry, "periods") else {
                return None;
            };
            Some(WeeklySlot {
                day: small(&entry["day"]).filter(|day| *day > 0)?,
                from: small(from)?,
                to: small(to)?,
            })
        })
        .collect()
}

/// When something takes place every week, by the clock as the timetable draws
/// it: a course may have its own times, and an event always has.
struct ClassTime {
    day: u8,
    start: String,
    end: String,
}

fn times_overlap(one: &[ClassTime], other: &[ClassTime]) -> bool {
    one.iter().any(|a| {
        other
            .iter()
            .any(|b| a.day == b.day && a.start < b.end && b.start < a.end)
    })
}

fn on_days<'a>(
    row: &'a Value,
    (start, end): (String, String),
) -> impl Iterator<Item = ClassTime> + 'a {
    array(row, "days")
        .iter()
        .filter_map(small)
        .map(move |day| ClassTime {
            day,
            start: start.clone(),
            end: end.clone(),
        })
}

fn course_times(course: &Value, teaching: &[TeachingPeriod]) -> Vec<ClassTime> {
    array(course, "meetings")
        .iter()
        .filter_map(|meeting| Some(on_days(meeting, meeting_clock(meeting, teaching).ok()?)))
        .flatten()
        .collect()
}

fn event_times(event: &Value) -> Vec<ClassTime> {
    canonical_clock(text(event, "startTime"))
        .zip(canonical_clock(text(event, "endTime")))
        .filter(|(start, end)| start < end)
        .into_iter()
        .flat_map(|clock| on_days(event, clock))
        .collect()
}

/// The quarters an offering is planned into when it is added in `term`: all
/// its teaching quarters of that year when `term` is one of them, otherwise
/// `term` alone.
pub(crate) fn planned_terms(offering: &Value, term: &str) -> Vec<String> {
    let quarters = || array(offering, "quarters").iter().filter_map(Value::as_str);
    match term.split_once('-') {
        Some((year, quarter)) if quarters().any(|q| q == quarter) => quarters()
            .filter(|q| matches!(*q, "1Q" | "2Q" | "3Q" | "4Q"))
            .map(|q| format!("{year}-{q}"))
            .collect(),
        _ => vec![term.to_owned()],
    }
}

/// A course on the timetable of one quarter.
struct PlacedCourse {
    course_id: String,
    offering_id: Option<String>,
    code: String,
    times: Vec<ClassTime>,
    /// A plan draft in the quarter on screen with no placement of its own
    /// there: taking it off frees the slot.
    replaceable: bool,
}

impl PlacedCourse {
    fn is(&self, offering: &Value) -> bool {
        match &self.offering_id {
            Some(id) => offering["id"] == id.as_str(),
            None => !self.code.is_empty() && self.code == text(offering, "code"),
        }
    }

    /// Whether the two meet at the same time. 演習 and 実験 of one class take
    /// turns in their slot, so they do not.
    fn clashes(&self, code: &str, times: &[ClassTime]) -> bool {
        !alternation::take_turns(&self.code, code) && times_overlap(&self.times, times)
    }
}

/// The courses on the timetable of the quarter on screen and the other
/// quarters of its year, where an added course may be planned too.
pub(crate) struct Timetable {
    term: String,
    quarters: BTreeMap<String, Vec<PlacedCourse>>,
    /// The person's own weekly events in the quarter on screen.
    events: Vec<ClassTime>,
    teaching: Vec<TeachingPeriod>,
}

impl Timetable {
    pub(crate) fn new(workspace: &Value, term: &str) -> Result<Self, ScheduleError> {
        let teaching = teaching_periods(workspace)?;
        let year = term.split_once('-').map_or(term, |(year, _)| year);
        let mut quarters: BTreeMap<_, _> = ["1Q", "2Q", "3Q", "4Q"]
            .iter()
            .map(|quarter| format!("{year}-{quarter}"))
            .map(|quarter| {
                let placed = placed_courses(workspace, &quarter, &teaching);
                (quarter, placed)
            })
            .collect();
        if let Some(on_screen) = quarters.get_mut(term) {
            mark_replaceable(on_screen, workspace, term);
        }
        let events = array(workspace, "events")
            .iter()
            .filter(|row| visible(row) && row["termId"] == term)
            .flat_map(event_times)
            .collect();
        Ok(Self {
            term: term.to_owned(),
            quarters,
            events,
            teaching,
        })
    }

    /// The same timetable for adding `offerings` in one go: courses added
    /// together never replace each other.
    pub(crate) fn adding(mut self, offerings: &[Value]) -> Self {
        for course in self.quarters.values_mut().flatten() {
            course.replaceable &= !offerings.iter().any(|offering| course.is(offering));
        }
        self
    }

    fn placed_in(&self, term: &str) -> &[PlacedCourse] {
        self.quarters.get(term).map_or(&[], Vec::as_slice)
    }

    /// Whether the quarter on screen already has this offering.
    pub(super) fn has(&self, offering: &Value) -> bool {
        self.placed_in(&self.term).iter().any(|c| c.is(offering))
    }

    /// The periods taken in the quarter on screen: every teaching block a
    /// class touches.
    pub(super) fn busy(&self) -> Vec<WeeklySlot> {
        self.placed_in(&self.term)
            .iter()
            .flat_map(|course| &course.times)
            .filter_map(|time| {
                let touched = || {
                    self.teaching
                        .iter()
                        .filter(|block| time.start < block.end_time && block.start_time < time.end)
                };
                Some(WeeklySlot {
                    day: time.day,
                    from: touched().next()?.periods[0],
                    to: touched().next_back()?.periods[1],
                })
            })
            .collect()
    }

    fn times(&self, offering: &Value) -> Vec<ClassTime> {
        offering_slots(offering)
            .into_iter()
            .filter_map(|slot| {
                let (start, end) = clock_for_periods(&self.teaching, [slot.from, slot.to]).ok()?;
                Some(ClassTime {
                    day: slot.day,
                    start: start.to_owned(),
                    end: end.to_owned(),
                })
            })
            .collect()
    }

    /// Whether one of the person's own events overlaps the offering.
    pub(super) fn clashes_with_event(&self, offering: &Value) -> bool {
        times_overlap(&self.events, &self.times(offering))
    }

    /// The other courses at its times, in every quarter it is planned into.
    fn clashing(&self, offering: &Value) -> Vec<&PlacedCourse> {
        let times = self.times(offering);
        if times.is_empty() {
            return Vec::new();
        }
        let code = text(offering, "code");
        planned_terms(offering, &self.term)
            .iter()
            .flat_map(|term| self.placed_in(term))
            .filter(|course| !course.is(offering) && course.clashes(code, &times))
            .collect()
    }

    /// What adding the offering does. It replaces only when every course it
    /// clashes with, in any of its quarters, is replaceable, so a replacement
    /// never keeps a clash.
    pub(crate) fn addition(&self, offering: &Value) -> Addition {
        let clashing = self.clashing(offering);
        if clashing.is_empty() {
            Addition::Free
        } else if clashing.iter().all(|course| course.replaceable) {
            Addition::Replaces {
                course_ids: clashing.iter().map(|c| c.course_id.clone()).collect(),
            }
        } else {
            Addition::KeepsClash
        }
    }

    /// The offering ids of the drafts adding the offering takes the place of.
    pub(crate) fn replaced_offerings(&self, offering: &Value) -> Vec<&str> {
        match self.addition(offering) {
            Addition::Replaces { .. } => self
                .clashing(offering)
                .into_iter()
                .filter_map(|course| course.offering_id.as_deref())
                .collect(),
            Addition::Free | Addition::KeepsClash => Vec::new(),
        }
    }

    /// Whether adding the offerings leaves a clash: with a course that stays,
    /// or between two of them in a quarter they share. One already on screen
    /// brings no new clash.
    pub(crate) fn leaves_clash(&self, offerings: &[Value]) -> bool {
        let added: Vec<_> = offerings.iter().filter(|o| !self.has(o)).collect();
        let meet_together = |one: &Value, other: &Value| {
            let terms = planned_terms(other, &self.term);
            one["id"] != other["id"]
                && !alternation::take_turns(text(one, "code"), text(other, "code"))
                && times_overlap(&self.times(one), &self.times(other))
                && planned_terms(one, &self.term)
                    .iter()
                    .any(|term| terms.contains(term))
        };
        added.iter().enumerate().any(|(index, offering)| {
            self.addition(offering) == Addition::KeepsClash
                || added[..index]
                    .iter()
                    .any(|other| meet_together(offering, other))
        })
    }
}

fn placed_courses(workspace: &Value, term: &str, teaching: &[TeachingPeriod]) -> Vec<PlacedCourse> {
    scheduled_courses(workspace, term)
        .iter()
        .map(|course| PlacedCourse {
            course_id: text(course, "id").to_owned(),
            offering_id: course["offeringId"].as_str().map(str::to_owned),
            code: text(course, "code").to_owned(),
            times: course_times(course, teaching),
            replaceable: false,
        })
        .collect()
}

fn mark_replaceable(placed: &mut [PlacedCourse], workspace: &Value, term: &str) {
    let named = |table: &str, key: &str| -> HashSet<&str> {
        array(workspace, table)
            .iter()
            .filter(|row| visible(row) && row["termId"] == term)
            .filter_map(|row| row[key].as_str())
            .collect()
    };
    let planned = named("planItems", "offeringId");
    let members = named("memberships", "courseId");
    for course in placed {
        course.replaceable = course
            .offering_id
            .as_deref()
            .is_some_and(|id| planned.contains(id))
            && !members.contains(course.course_id.as_str());
    }
}
