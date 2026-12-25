//! The old session format (slotledger `j3nsh5`, `7crxyp`): single-session
//! changes in `scheduleOverrides` and added dates in a course's
//! `extraClasses`. The store converts them to session records where they
//! enter (opening an old store, an old cloud copy, an old backup); nothing
//! else reads them.
//!
//! An old change names its session by the position of the course's meeting,
//! and does not say when the session was published. It is placed where the
//! old format shows it: the meeting at that position now.
use super::converted::{LegacyRows, Stored};
use super::write::{cancelled_here, change_lesson, reference, SessionChange};
use super::{block_slot, clock_time, joined, CourseDay, CourseSessions};
use crate::error::RuleError;
use crate::schedule::occurrence::contracts::SessionMark;
use crate::schedule::occurrence::sessions::key_date;
use crate::schedule::session_diff::{
    Base, Delta, Draft, Edit, Exam, Slot, Target, Time, UserEdits,
};
use crate::workspace::contracts::ScheduleChange;
use crate::workspace::dates::parse_civil_date;
use chrono::NaiveDate;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// The old input a converted record holds: an old session change, by its
/// key, or a date a course's `extraClasses` added.
pub(super) enum Origin {
    Change { key: String },
    Added { date: String },
}

/// One converted record (slotledger `7crxyp`): what one old input says on its
/// own, about the lesson it names. Old inputs of one lesson are records of
/// one lesson, which a read merges field by field like any other.
pub(super) struct Converted {
    pub origin: Origin,
    pub target: Target,
    pub delta: Delta,
}

/// What the one-time conversion of the old session format writes
/// (slotledger `7crxyp`, `j3nsh5`): new session records, the old session
/// rows they now hold, to be deleted, and the added dates they hold, to leave
/// each course's `extraClasses`.
///
/// Each old input becomes one record of its own (`converted`), the same
/// whichever device converts it, and however often: its id comes from that
/// input alone and each of its fields keeps the time the person wrote or
/// cleared it there. Converting is no edit of the person's, so an edit
/// another device made since, the removal of the record included, stays the
/// later one; and an old change the person took back before converting
/// becomes a removed record, so another device's copy of it does not come
/// back. A retired old row is marked `converted`, so its removal is not
/// taken for the person's. An old change no lesson takes any longer names
/// its own lesson, which is gone: it waits for the person.
#[derive(Debug, Default)]
pub struct SessionConversion {
    pub records: Vec<Value>,
    pub retired: Vec<String>,
    pub converted_dates: BTreeMap<String, BTreeSet<String>>,
}

impl SessionConversion {
    pub fn is_empty(&self) -> bool {
        self.records.is_empty() && self.retired.is_empty() && self.converted_dates.is_empty()
    }
}

/// The conversion of every old session change and added date the workspace
/// still holds. `stored` gives the old rows' write history.
pub fn convert_legacy_sessions(
    workspace: &Value,
    school: &crate::schedule::school_reads::SchoolReads,
    stored: &LegacyRows,
) -> Result<SessionConversion, RuleError> {
    use crate::schedule::course_scope::placement_terms;
    use crate::workspace::contracts::ScheduleOverride;
    use crate::workspace::rows;
    let mut dates = BTreeMap::new();
    let old = Stored::new(workspace, stored);
    let mut records = BTreeMap::new();
    let mut retire = BTreeSet::new();
    for row in old.withdrawn(&mut retire)? {
        records.insert(row["id"].as_str().unwrap_or_default().to_owned(), row);
    }
    for term in placement_terms(workspace) {
        let sessions = CourseSessions::for_term(workspace, school, &term)?;
        for (course, changes) in sessions.legacy_layers(&old, &mut dates)? {
            for change in changes {
                if let Origin::Change { key } = &change.origin {
                    retire.insert(key.clone());
                }
                let row = old.record(&course, change)?;
                records.insert(row["id"].as_str().unwrap_or_default().to_owned(), row);
            }
        }
    }
    Ok(SessionConversion {
        converted_dates: dates,
        records: records.into_values().collect(),
        retired: rows::all::<ScheduleOverride>(workspace)
            .filter(|row| retire.contains(&row.change.target_key))
            .map(|row| row.meta.id)
            .collect(),
    })
}

/// What `after` says of the lesson `at` that `under` does not: the units of
/// it that differ, with `after`'s values.
fn alone(under: &UserEdits, after: &UserEdits, at: Target) -> Delta {
    let Some(now) = after.changes.get(&at) else {
        return Delta::default();
    };
    let Some(was) = under.changes.get(&at) else {
        return now.clone();
    };
    let mut delta = Delta::default();
    for unit in Delta::units() {
        let (mut a, mut b) = (Delta::default(), Delta::default());
        a.copy_unit(unit, was);
        b.copy_unit(unit, now);
        if a != b {
            delta.copy_unit(unit, now);
        }
    }
    delta
}

pub(super) fn names_course(key: &str, course: &str) -> bool {
    key.strip_prefix(course)
        .is_some_and(|rest| rest.starts_with("-weekly-") || rest.starts_with("-extra-"))
}

impl CourseSessions<'_> {
    /// What the conversion makes of the old format's changes and added
    /// dates, by course.
    /// Each course is read over the whole term, as a write reads it, so a
    /// converted change records the lessons either side of it in the term.
    fn legacy_layers(
        &self,
        old: &Stored<'_>,
        converted_dates: &mut BTreeMap<String, BTreeSet<String>>,
    ) -> Result<BTreeMap<String, Vec<Converted>>, RuleError> {
        // A move joins its original date, its destination and its exam.
        // Only the first two seed the search for affected courses.
        let mut days = BTreeSet::new();
        let mut links = Vec::new();
        for (key, change) in &self.changes {
            let mut dates: Vec<_> = [key_date(key), change.session_date()]
                .into_iter()
                .flatten()
                .filter_map(|date| parse_civil_date(date).ok())
                .collect();
            days.extend(dates.iter().copied());
            let exam = change.exam.as_ref().and_then(|exam| exam.date.as_deref());
            dates.extend(exam.and_then(|date| parse_civil_date(date).ok()));
            links.push(dates);
        }
        for course in &self.courses {
            let added = course.extra_classes().iter();
            days.extend(added.filter_map(|date| parse_civil_date(date).ok()));
        }
        let mut courses = BTreeSet::new();
        for date in joined(&links, days) {
            courses.extend(self.day_feeds(&date.to_string())?.keys().cloned());
        }
        // A course whose lesson an old change names is read, whether or not
        // that lesson is still published.
        courses.extend(self.changes.keys().filter_map(|key| {
            self.courses
                .iter()
                .find(|course| names_course(key, &course.meta.id))
                .map(|row| row.meta.id.clone())
        }));
        let mut layers = BTreeMap::new();
        for course in courses {
            let term = self.term_reach(&course, Some(&UserEdits::empty(&course)));
            let dates = joined(&links, term);
            let found = self.course_day(&course, &dates)?;
            for (_, block) in &found.added {
                converted_dates
                    .entry(course.clone())
                    .or_default()
                    .insert(block.date.clone());
            }
            let layer = self.legacy_user(&course, found, &dates, old)?;
            layers.insert(course, layer);
        }
        Ok(layers)
    }

    /// Apply old changes in save order. For equal times retain the key order.
    fn saved_changes(&self, dates: &BTreeSet<NaiveDate>) -> Vec<(&str, &ScheduleChange)> {
        let mut saved: Vec<_> = self
            .changes
            .iter()
            .filter_map(|(key, change)| {
                let date = parse_civil_date(key_date(key)?).ok()?;
                dates.contains(&date).then_some((key.as_str(), change))
            })
            .collect();
        saved.sort_by_key(|(key, _)| {
            self.changed_at
                .get(*key)
                .map(String::as_str)
                .unwrap_or_default()
        });
        saved
    }

    /// What the conversion makes of the stored changes and added dates of the
    /// old format for the course (slotledger `j3nsh5`): the record each makes
    /// on its own.
    fn legacy_user(
        &self,
        course: &str,
        day: CourseDay,
        dates: &BTreeSet<NaiveDate>,
        old: &Stored<'_>,
    ) -> Result<Vec<Converted>, RuleError> {
        use crate::schedule::session_diff::Availability;
        let base = Base::fold(course, &self.periods, Availability::Complete, day.feeds)?;
        let published = |slot: Slot| Target {
            slot: base.canonical(slot),
            added: false,
        };
        // An old change names a weekly session by its meeting's position.
        let mut targets = BTreeMap::<String, Target>::new();
        for (slot, block) in day.drawn {
            let target = published(slot);
            if let Some(legacy) = self.legacy_key(&block.key) {
                targets.insert(legacy, target);
            }
            targets.insert(block.key, target);
        }
        let saved = self.saved_changes(dates);
        // Which lesson each added date is depends on where the person's
        // changes to the published lessons put them: read those first.
        let mut moved = UserEdits::empty(course);
        for (key, change) in &saved {
            if let Some(&at) = targets.get(*key) {
                moved = apply_change(&base, &moved, at, change).unwrap_or(moved);
            }
        }
        let none = UserEdits::empty(course);
        // A lesson of the person's own where the published lessons and the
        // person's moves leave the slot free; where only a move of theirs
        // holds it, one too, and the two wait for them (an occupied slot).
        let own = |slot: Slot| {
            base.extra(&moved, slot)
                .or_else(|_| base.extra(&none, slot))
                .ok()
        };
        let room = |room: &str| Draft {
            room: Edit::Set(Some(room.to_owned())),
            ..Draft::default()
        };
        let mut outcomes = Vec::new();
        // What the records made so far say of each lesson: what the next old
        // change of it is read over, as it was saved over them.
        let mut so_far = UserEdits::empty(course);
        // A weekly session the old format drew only because a change marked
        // it as running, on a day teaching another weekday's timetable: a
        // lesson of the person's own, in that change's record.
        let mut running = BTreeSet::new();
        for (key, _) in &saved {
            if targets.contains_key(*key) {
                continue;
            }
            let Some(block) = self.legacy_running(key) else {
                continue;
            };
            let Some(slot) = block_slot(&block) else {
                continue;
            };
            if block.course_id.as_deref() != Some(course) {
                continue;
            }
            let Some(form) = own(slot) else {
                continue;
            };
            let at = Target { slot, added: true };
            let Ok(made) = none.change(&form, room(&block.room)) else {
                continue;
            };
            so_far = so_far.put(at, made.changes.get(&at).cloned().unwrap_or_default());
            targets.insert(block.key, at);
            running.insert(*key);
        }
        for (slot, block) in day.added {
            let at = published(slot);
            // An added date revives a cancelled class, creates a lesson in
            // a free slot, or refers to the class already meeting there.
            let (target, made) = if cancelled_here(&base, &moved, at) {
                (
                    at,
                    change_lesson(&base, &none, at, SessionChange::Mark(SessionMark::Class)),
                )
            } else if let Some(form) = own(slot) {
                (
                    Target { slot, added: true },
                    none.change(&form, room(&block.room)),
                )
            } else {
                targets.insert(block.key, at);
                continue;
            };
            targets.insert(block.key, target);
            if let Ok(made) = made {
                let delta = made.changes.get(&target).cloned().unwrap_or_default();
                so_far = so_far.put(target, delta.clone());
                outcomes.push(Converted {
                    origin: Origin::Added { date: block.date },
                    target,
                    delta,
                });
            }
        }
        for (key, change) in saved {
            // Its added date may already be a record on this device. Use
            // that record's target, even if the meetings changed meanwhile.
            if let Some(id) = old.converted_date(course, key)? {
                if let Some(date) = self.layers.get(course).and_then(|u| u.records().get(&id)) {
                    targets.insert(key.to_owned(), date.target);
                    so_far = so_far.put(date.target, date.delta.clone());
                }
            }
            // The change's own record: what it says over the records made so
            // far of its lesson, the lesson the person added included. One
            // that made its lesson holds that lesson too.
            let placed = targets.get(key).and_then(|&at| {
                let under = so_far.within(|target| *target == at);
                Some((at, apply_change(&base, &under, at, change)?, under))
            });
            let Some((at, mine, under)) = placed else {
                outcomes.extend(self.unplaced(&base, course, key, change));
                continue;
            };
            let over = if running.contains(key) { &none } else { &under };
            so_far = so_far.put(at, mine.changes.get(&at).cloned().unwrap_or_default());
            outcomes.push(Converted {
                origin: Origin::Change {
                    key: key.to_owned(),
                },
                target: at,
                delta: alone(over, &mine, at),
            });
        }
        Ok(outcomes)
    }

    /// A missing weekly lesson is still identifiable by its meeting.
    /// Other unplaceable changes wait until their exact source is known.
    fn unplaced(
        &self,
        published: &Base,
        course: &str,
        key: &str,
        change: &ScheduleChange,
    ) -> Option<Converted> {
        use crate::schedule::session_diff::{Availability, Feed, Published, Source};
        let date = key_date(key)?;
        let (row, _, meeting) = self.weekly_meeting(key)?;
        if row.meta.id != course {
            return None;
        }
        let (start, end) = super::super::times::meeting_clock(meeting, &self.periods).ok()?;
        let slot = Slot {
            date: parse_civil_date(date).ok()?,
            time: clock_time(Some(&start), Some(&end))?,
        };
        if published.get(published.canonical(slot)).is_some() {
            return None;
        }
        // What the lesson was published as is not known: the record keeps
        // only what the person said.
        let feed = Feed {
            source: Source::Derived,
            slot,
            facts: Some(Published::default()),
        };
        let gone = Base::fold(course, &self.periods, Availability::Complete, vec![feed]).ok()?;
        let at = Target { slot, added: false };
        let none = UserEdits::empty(course);
        let made = apply_change(&gone, &none, at, change)?;
        let mut delta = alone(&none, &made, at);
        delta.nearby = Some(published.neighbours(slot).ok()?);
        Some(Converted {
            origin: Origin::Change {
                key: key.to_owned(),
            },
            target: at,
            delta,
        })
    }
}

/// The person's stored `change` to the session at `at`, in their layer. None
/// when it cannot be read there; the agenda then shows the session as
/// published, as it did a change it could not read.
fn apply_change(
    base: &Base,
    user: &UserEdits,
    at: Target,
    change: &ScheduleChange,
) -> Option<UserEdits> {
    let form = base.open(user, &reference(base, at)).ok()?;
    if change.hidden {
        return user.hide(&form).ok();
    }
    let lesson = base.get(at.slot).filter(|_| !at.added);
    let seen = lesson.map_or(at.slot, |lesson| lesson.when);
    let mark = change.mark.as_deref().and_then(|value| value.parse().ok());
    // Leave an unreadable exam at the class's day, time and room.
    let exam = change
        .exam
        .as_ref()
        .filter(|_| matches!(mark, Some(SessionMark::Exam | SessionMark::Quiz)))
        .and_then(exam_of)
        .map_or(Edit::Leave, |exam| Edit::Set(Some(exam)));
    let when = moved_to(change, seen);
    // Moved to another day, the session takes place there, whatever
    // cancelled it on its own day.
    let elsewhere = when.is_some_and(|to| to.date != seen.date);
    let cancelled = lesson.is_some_and(|lesson| lesson.mark == SessionMark::Cancelled);
    let mark = mark.or((elsewhere && cancelled).then_some(SessionMark::Class));
    let text = |value: &Option<String>| value.clone().map_or(Edit::Leave, |s| Edit::Set(Some(s)));
    let draft = Draft {
        when: when.map_or(Edit::Leave, Edit::Set),
        mark: mark.map_or(Edit::Leave, Edit::Set),
        room: text(&change.room),
        title: text(&change.title),
        exam,
    };
    user.change(&form, draft).ok()
}

fn exam_of(exam: &crate::workspace::contracts::SessionExam) -> Option<Exam> {
    let date = exam
        .date
        .as_deref()
        .map(parse_civil_date)
        .transpose()
        .ok()?;
    let (start, end) = (exam.start_time.as_deref(), exam.end_time.as_deref());
    let time = match (start, end) {
        (None, None) => None,
        _ => Some(clock_time(start, end)?),
    };
    Some(Exam {
        date,
        time,
        room: exam.room.clone(),
    })
}

/// Where a change moves the session: its date and times over those it had.
fn moved_to(change: &ScheduleChange, seen: Slot) -> Option<Slot> {
    if change.date.is_none()
        && change.periods.is_none()
        && change.start_time.is_none()
        && change.end_time.is_none()
    {
        return None;
    }
    let date = match change.date.as_deref() {
        Some(date) => parse_civil_date(date).ok()?,
        None => seen.date,
    };
    let time = clock_time(change.start_time.as_deref(), change.end_time.as_deref())
        .or_else(|| change.periods.map(|(a, b)| Time::Periods([a, b])))
        .unwrap_or(seen.time);
    Some(Slot { date, time })
}
