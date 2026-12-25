//! The old session format (slotledger `j3nsh5`, `7crxyp`): single-session
//! changes in `scheduleOverrides` and added dates in a course's
//! `extraClasses`. The store converts them to session records once; until it
//! has, a read lays them under the records as the conversion will write them.
//!
//! An old change names its session by the position of the course's meeting,
//! and does not say when the session was published. It is placed where the
//! old format shows it: the meeting at that position now.
use super::converted::{added, record_id, LegacyRows, Stored, Withdrawal};
use super::{block_slot, clock_time, joined, spans_meet, CourseDay, CourseSessions};
use crate::error::RuleError;
use crate::schedule::occurrence::contracts::SessionMark;
use crate::schedule::occurrence::sessions::key_date;
use crate::schedule::session_diff::{
    Base, Delta, Draft, Edit, EditRef, Exam, Slot, Target, Time, UserEdits,
};
use crate::workspace::contracts::ScheduleChange;
use crate::workspace::dates::parse_civil_date;
use chrono::NaiveDate;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// The added dates a conversion placed, by course.
#[derive(Default)]
pub(crate) struct Handled {
    pub dates: BTreeMap<String, BTreeSet<String>>,
}

/// The old input a converted record holds: an old session change, by its
/// key, or a date a course's `extraClasses` added.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Origin {
    Change { key: String },
    Added { course: String, date: String },
}

/// One converted record (slotledger `7crxyp`): what one old input says on its
/// own, about the lesson it names. Old inputs of one lesson are records of
/// one lesson, which a read merges field by field like any other.
#[derive(Clone, Debug)]
pub(crate) struct Converted {
    pub origin: Origin,
    pub target: Target,
    pub delta: Delta,
}

/// What the conversion makes of one old input. An old change it makes
/// neither of stays as it is and is tried again on the next conversion.
#[derive(Clone, Debug)]
pub(crate) enum Outcome {
    /// The record the input makes.
    Record(Box<Converted>),
    /// An old change of a date the person added and took out since: it goes
    /// with the date, removed when the date was.
    Withdrawn {
        key: String,
        course: String,
        date: String,
    },
}

impl Outcome {
    /// The old change the outcome takes the place of, which the conversion
    /// retires.
    fn key(&self) -> Option<&str> {
        match self {
            Outcome::Record(one) => match &one.origin {
                Origin::Change { key } => Some(key),
                Origin::Added { .. } => None,
            },
            Outcome::Withdrawn { key, .. } => Some(key),
        }
    }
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
    let mut handled = Handled::default();
    let old = Stored::new(workspace, stored);
    // What the conversion retired already and placed over meetings the course
    // has changed since is read again, as converting the merged copy would.
    let (again, dates) = old.replaced();
    let reread;
    let workspace = if again.is_empty() && dates.is_empty() {
        workspace
    } else {
        reread = with_inputs(workspace, again, &dates);
        &reread
    };
    let mut records = BTreeMap::<String, Value>::new();
    let mut retire = BTreeSet::<String>::new();
    for term in placement_terms(workspace) {
        let sessions = CourseSessions::for_term(workspace, school, &term)?;
        for (course, (_, outcomes)) in sessions.legacy_layers(&mut handled)? {
            for outcome in outcomes {
                let (row, done) = match &outcome {
                    Outcome::Record(one) => (Some(old.record(&course, one)?), true),
                    Outcome::Withdrawn { key, course, date } => {
                        match old.withdrawal(key, course, date)? {
                            Withdrawal::Remove(row) => (Some(row), true),
                            Withdrawal::Retire => (None, true),
                            Withdrawal::Keep => (None, false),
                        }
                    }
                };
                if done {
                    retire.extend(outcome.key().map(str::to_owned));
                }
                if let Some(row) = row {
                    let id = row["id"].as_str().unwrap_or_default().to_owned();
                    records.insert(id, row);
                }
            }
        }
    }
    for row in old.withdrawn()? {
        let id = row["id"].as_str().unwrap_or_default().to_owned();
        records.entry(id).or_insert(row);
    }
    Ok(SessionConversion {
        converted_dates: handled.dates,
        records: records.into_values().collect(),
        retired: rows::all::<ScheduleOverride>(workspace)
            .filter(|row| retire.contains(&row.change.target_key))
            .map(|row| row.meta.id)
            .collect(),
    })
}

/// `workspace` with the old inputs `rows` and `dates` (`Stored::replaced`)
/// in it again, to convert.
fn with_inputs(
    workspace: &Value,
    rows: Vec<Value>,
    dates: &BTreeMap<String, Vec<String>>,
) -> Value {
    let mut again = workspace.clone();
    if let Some(changes) = again["scheduleOverrides"].as_array_mut() {
        changes.extend(rows);
    }
    for course in again["courses"].as_array_mut().into_iter().flatten() {
        let Some(added) = course["id"].as_str().and_then(|id| dates.get(id)).cloned() else {
            continue;
        };
        if !course["overrides"].is_object() {
            course["overrides"] = serde_json::json!({});
        }
        let listed = &mut course["overrides"]["extraClasses"];
        if !listed.is_array() {
            *listed = serde_json::json!([]);
        }
        if let Some(listed) = listed.as_array_mut() {
            listed.extend(added.into_iter().map(Value::from));
        }
    }
    again
}

/// What `after` says of the lesson `at` that `under` does not: the units of
/// it that differ, with `after`'s values.
fn alone(under: &UserEdits, after: &UserEdits, at: Target) -> Delta {
    let was = under.changes.get(&at).cloned().unwrap_or_default();
    let now = after.changes.get(&at).cloned().unwrap_or_default();
    let mut delta = Delta::default();
    for unit in Delta::units() {
        let (mut a, mut b) = (Delta::default(), Delta::default());
        a.copy_unit(unit, &was);
        b.copy_unit(unit, &now);
        if a != b {
            delta.copy_unit(unit, &now);
        }
    }
    delta
}

/// The field of an old session change a unit of the person's layer holds;
/// none for one the conversion derives.
pub(super) fn old_field(unit: &str) -> Option<&'static str> {
    match unit {
        "when" => Some("when"),
        "presence" => Some("hidden"),
        "room" => Some("room"),
        "mark" => Some("mark"),
        "title" => Some("title"),
        "exam" => Some("exam"),
        _ => None,
    }
}

impl CourseSessions<'_> {
    /// The old format's changes and added dates as the person's layer, by
    /// course, and the record each makes on its own (the one-time
    /// conversion).
    /// Each course is read over the whole term, as a write reads it, so a
    /// converted change records the lessons either side of it in the term.
    fn legacy_layers(
        &self,
        handled: &mut Handled,
    ) -> Result<BTreeMap<String, (UserEdits, Vec<Outcome>)>, RuleError> {
        let mut days = BTreeSet::new();
        for (key, change) in &self.changes {
            days.extend(key_date(key).and_then(|date| parse_civil_date(date).ok()));
            days.extend(
                change
                    .session_date()
                    .and_then(|date| parse_civil_date(date).ok()),
            );
        }
        for course in &self.courses {
            let added = course.extra_classes().iter();
            days.extend(added.filter_map(|date| parse_civil_date(date).ok()));
        }
        let mut courses = BTreeSet::new();
        for date in joined(&self.legacy_links(), days) {
            courses.extend(self.day_feeds(&date.to_string())?.keys().cloned());
        }
        // A course whose lesson an old change names is read, whether or not
        // that lesson is still published.
        courses.extend(self.changes.keys().filter_map(|key| {
            let named = |course: &&crate::workspace::contracts::Course| {
                ["-weekly-", "-extra-"]
                    .iter()
                    .any(|kind| key.starts_with(&format!("{}{kind}", course.meta.id)))
            };
            self.courses
                .iter()
                .find(named)
                .map(|row| row.meta.id.clone())
        }));
        let mut layers = BTreeMap::new();
        for course in courses {
            let dates = self.term_reach(&course, Some(&UserEdits::empty(&course)));
            let found = self.course_day(&course, &dates)?;
            let layer = self.legacy_user(&course, found, &dates, handled)?;
            layers.insert(course, layer);
        }
        Ok(layers)
    }

    /// The person's `records` of `course` over `dates`, with the old changes
    /// not yet converted (a copy merged a moment ago) under them: field by
    /// field, what a record says wins and the rest of the old change stands.
    pub(super) fn with_legacy(
        &self,
        course: &str,
        day: &CourseDay,
        dates: &BTreeSet<NaiveDate>,
        records: UserEdits,
    ) -> Result<UserEdits, RuleError> {
        let pending = !day.added.is_empty()
            || self.changes.keys().any(|key| {
                key_date(key)
                    .and_then(|date| parse_civil_date(date).ok())
                    .is_some_and(|date| dates.contains(&date))
            });
        if !pending {
            return Ok(records);
        }
        let (mut user, _) =
            self.legacy_user(course, day.clone(), dates, &mut Handled::default())?;
        for (target, delta) in &records.changes {
            let mut merged = user.changes.get(target).cloned().unwrap_or_default();
            for unit in Delta::units() {
                if delta.has_unit(unit) {
                    merged.copy_unit(unit, delta);
                }
            }
            user = user.put(*target, merged);
        }
        Ok(user)
    }

    /// The person's layer the stored changes and added dates of the old
    /// format make for the course (slotledger `j3nsh5`), as a read shows them
    /// before the conversion; and the record each of them makes on its own,
    /// which the conversion writes.
    fn legacy_user(
        &self,
        course: &str,
        day: CourseDay,
        dates: &BTreeSet<NaiveDate>,
        handled: &mut Handled,
    ) -> Result<(UserEdits, Vec<Outcome>), RuleError> {
        use crate::schedule::session_diff::Availability;
        let base = Base::fold(course, &self.periods, Availability::Complete, day.feeds)?;
        let published = |slot: Slot| Target {
            slot: base.canonical(slot),
            added: false,
        };
        // An old change names a weekly session by its meeting's position.
        let mut targets = BTreeMap::<String, Target>::new();
        for (slot, block) in &day.drawn {
            targets.insert(block.key.clone(), published(*slot));
            if let Some(legacy) = self.legacy_key(&block.key) {
                targets.insert(legacy, published(*slot));
            }
        }
        // The changes in the order they were saved, so each field holds the
        // person's latest word on it, as a synced record does.
        let mut saved: Vec<(&String, &ScheduleChange)> = self
            .changes
            .iter()
            .filter(|(key, _)| {
                key_date(key)
                    .and_then(|date| parse_civil_date(date).ok())
                    .is_some_and(|date| dates.contains(&date))
            })
            .collect();
        saved.sort_by_key(|(key, _)| self.changed_at.get(*key).cloned().unwrap_or_default());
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
        let mut user = UserEdits::empty(course);
        let mut outcomes = Vec::new();
        // What the records made so far say of each lesson: what the next old
        // change of it is read over, as it was saved over them.
        let mut so_far = UserEdits::empty(course);
        // A weekly session the old format drew only because a change marked
        // it as running, on a day teaching another weekday's timetable: a
        // lesson of the person's own, in that change's record.
        let mut running = BTreeSet::new();
        for (key, _) in &saved {
            let Some(block) = self.legacy_running(key) else {
                continue;
            };
            let Some(slot) = block_slot(&block) else {
                continue;
            };
            if block.course_id.as_deref() != Some(course) || targets.contains_key(*key) {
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
            user = user.change(&form, room(&block.room)).unwrap_or(user);
            targets.insert((*key).clone(), at);
            running.insert((*key).clone());
        }
        for (slot, block) in day.added {
            let at = published(slot);
            handled
                .dates
                .entry(course.to_owned())
                .or_default()
                .insert(block.date.clone());
            let origin = Origin::Added {
                course: course.to_owned(),
                date: block.date.clone(),
            };
            // The published lesson there, as the person's changes leave it:
            // cancelled where it stood, or not there at all.
            let stays_cancelled = base.standing(at.slot, &moved).is_some_and(|(shown, held)| {
                !held && spans_meet(shown.when, at.slot, &self.periods)
            });
            if stays_cancelled {
                // An added date on a day the calendar cancelled the class
                // marks that session as running.
                targets.insert(block.key.clone(), at);
                let running = mark_draft(SessionMark::Class);
                user = edit(&base, &user, at, running.clone()).unwrap_or(user);
                if let Ok(made) = edit(&base, &none, at, running) {
                    so_far = so_far.put(at, made.changes.get(&at).cloned().unwrap_or_default());
                    outcomes.push(Outcome::Record(Box::new(Converted {
                        origin,
                        target: at,
                        delta: alone(&none, &made, at),
                    })));
                }
                continue;
            }
            match own(slot) {
                Some(form) => {
                    let mine = Target { slot, added: true };
                    targets.insert(block.key.clone(), mine);
                    user = user.change(&form, room(&block.room)).unwrap_or(user);
                    if let Ok(made) = none.change(&form, room(&block.room)) {
                        let delta = alone(&none, &made, mine);
                        so_far = so_far.put(mine, delta.clone());
                        outcomes.push(Outcome::Record(Box::new(Converted {
                            origin,
                            target: mine,
                            delta,
                        })));
                    }
                }
                // The course meets there already: the date is that session.
                None => {
                    targets.insert(block.key.clone(), at);
                }
            }
        }
        // An old change of a date the conversion made a lesson of already
        // (the date gone from `extraClasses` since): the record that date
        // made, found by the id it was given, and read over that record alone.
        for (key, _) in &saved {
            if targets.contains_key(*key) {
                continue;
            }
            if let Some(record) = self.converted_date(course, key) {
                targets.insert((*key).clone(), record.target);
                so_far = so_far.put(record.target, record.delta.clone());
            }
        }
        for (key, change) in saved {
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
            user = apply_change(&base, &user, at, change).unwrap_or(user);
            let over = if running.contains(key) { &none } else { &under };
            so_far = so_far.put(at, mine.changes.get(&at).cloned().unwrap_or_default());
            outcomes.push(Outcome::Record(Box::new(Converted {
                origin: Origin::Change { key: key.clone() },
                target: at,
                delta: alone(over, &mine, at),
            })));
        }
        Ok((user, outcomes))
    }

    /// The live record the conversion made of the date an old change of
    /// `course` names, by the id the date gave it (`converted`): none for
    /// another change, or where that record is gone.
    fn converted_date(
        &self,
        course: &str,
        key: &str,
    ) -> Option<&crate::schedule::session_diff::Record> {
        let date = key_date(key)?;
        if key != format!("{course}-extra-{date}") {
            return None;
        }
        let courses = self.workspace["courses"].as_array()?;
        let row = courses
            .iter()
            .find(|row| row["id"].as_str() == Some(course))?;
        let overlay = row["overlayId"].as_str().unwrap_or(course);
        let id = record_id(&added(overlay, date)).ok()?;
        self.layers.get(course)?.records().get(&id)
    }

    /// What becomes of an old change of `course` no lesson takes. One of a
    /// date the person added and took out since goes with the date. One
    /// whose weekly meeting has no lesson that day any more, nor any lesson
    /// at its slot, names that lesson, gone: it waits for the person
    /// (`Issue::Missing`), between the lessons either side of it in the term.
    /// Anything else (another course's change, a meeting gone, a slot another
    /// lesson holds) nothing names for sure: none, and it stays as it is.
    fn unplaced(
        &self,
        published: &Base,
        course: &str,
        key: &str,
        change: &ScheduleChange,
    ) -> Option<Outcome> {
        use crate::schedule::session_diff::{Availability, Feed, Published, Source};
        let date = key_date(key)?;
        if key == format!("{course}-extra-{date}") {
            return Some(Outcome::Withdrawn {
                key: key.to_owned(),
                course: course.to_owned(),
                date: date.to_owned(),
            });
        }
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
        // The lesson as it was published, its meeting's room included, so the
        // record holds what the person changed it from, as a device that
        // still has the lesson converts it.
        let gone_block = super::super::courses::meeting_occurrence(
            row,
            meeting,
            key.to_owned(),
            date,
            self.rooms,
            &self.periods,
        )?;
        let feed = Feed {
            source: Source::Derived,
            slot,
            facts: Some(Published {
                room: crate::schedule::session_diff::Input::Value(Some(gone_block.room)),
                mark: crate::schedule::session_diff::Input::Value(SessionMark::Class),
                ..Published::default()
            }),
        };
        let gone = Base::fold(course, &self.periods, Availability::Complete, vec![feed]).ok()?;
        let at = Target { slot, added: false };
        let none = UserEdits::empty(course);
        let made = apply_change(&gone, &none, at, change)?;
        let mut delta = alone(&none, &made, at);
        delta.nearby = Some(published.neighbours(slot).ok()?);
        Some(Outcome::Record(Box::new(Converted {
            origin: Origin::Change {
                key: key.to_owned(),
            },
            target: at,
            delta,
        })))
    }
}

pub(super) fn edit(
    base: &Base,
    user: &UserEdits,
    at: Target,
    draft: Draft,
) -> Result<UserEdits, RuleError> {
    let form = base.open(user, &reference(base, at))?;
    user.change(&form, draft)
}

pub(super) fn mark_draft(mark: SessionMark) -> Draft {
    Draft {
        mark: Edit::Set(mark),
        ..Draft::default()
    }
}

/// How the person's layer names the lesson `at` of `base`'s course.
pub(super) fn reference(base: &Base, at: Target) -> EditRef {
    EditRef {
        course: base.course().into(),
        original: at.slot,
        added: at.added,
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
    let seen = match base.get(at.slot) {
        Some(lesson) if !at.added => lesson.when,
        _ => at.slot,
    };
    let mark = match change.mark.as_deref() {
        Some("class") => Some(SessionMark::Class),
        Some("exam") => Some(SessionMark::Exam),
        Some("quiz") => Some(SessionMark::Quiz),
        Some("cancelled") => Some(SessionMark::Cancelled),
        _ => None,
    };
    let exam = match change
        .exam
        .as_ref()
        .filter(|_| matches!(mark, Some(SessionMark::Exam | SessionMark::Quiz)))
    {
        // An exam date or time that cannot be read leaves the exam at the
        // class's day, time and room.
        Some(exam) => match exam_of(exam) {
            Some(exam) => Edit::Set(Some(exam)),
            None => Edit::Leave,
        },
        None => Edit::Leave,
    };
    let when = moved_to(change, seen);
    // Moved to another day, the session takes place there, whatever
    // cancelled it on its own day.
    let elsewhere = when.is_some_and(|to| to.date != seen.date);
    let cancelled = !at.added
        && base
            .get(at.slot)
            .is_some_and(|lesson| lesson.mark == SessionMark::Cancelled);
    let mark = mark.or((elsewhere && cancelled).then_some(SessionMark::Class));
    let draft = Draft {
        when: when.map_or(Edit::Leave, Edit::Set),
        mark: mark.map_or(Edit::Leave, Edit::Set),
        room: change
            .room
            .clone()
            .map_or(Edit::Leave, |room| Edit::Set(Some(room))),
        title: change
            .title
            .clone()
            .map_or(Edit::Leave, |title| Edit::Set(Some(title))),
        exam,
    };
    user.change(&form, draft).ok()
}

fn exam_of(exam: &crate::workspace::contracts::SessionExam) -> Option<Exam> {
    let date = match exam.date.as_deref() {
        Some(date) => Some(parse_civil_date(date).ok()?),
        None => None,
    };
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
