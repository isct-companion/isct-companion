//! The old session format (slotledger `j3nsh5`, `7crxyp`): single-session
//! changes in `scheduleOverrides` and added dates in a course's
//! `extraClasses`. The store converts them to session records once; until it
//! has, a read lays them under the records as the conversion will write them.
//!
//! An old change names its session by the position of the course's meeting,
//! and does not say when the session was published. It is placed where the
//! old format shows it: the meeting at that position now.
use super::{clock_time, joined, spans_meet, CourseDay, CourseSessions};
use crate::error::RuleError;
use crate::schedule::occurrence::contracts::SessionMark;
use crate::schedule::occurrence::sessions::key_date;
use crate::schedule::session_diff::{
    Base, Delta, Draft, Edit, EditRef, Exam, Slot, Target, Time, UserEdits,
};
use crate::workspace::contracts::ScheduleChange;
use crate::workspace::dates::parse_civil_date;
use chrono::NaiveDate;
use std::collections::{BTreeMap, BTreeSet};

/// The old records a conversion placed: the session changes by key, and the
/// added dates by course.
#[derive(Default)]
pub(crate) struct Handled {
    pub keys: BTreeSet<String>,
    pub dates: BTreeMap<String, BTreeSet<String>>,
}

/// What the one-time conversion of the old session format writes
/// (slotledger `7crxyp`, `j3nsh5`): new session records, the old session
/// rows they now hold, to be deleted, and the added dates they hold, to leave
/// each course's `extraClasses`. A change the conversion cannot place stays
/// as it is and is tried again on the next conversion.
#[derive(Debug, Default)]
pub struct SessionConversion {
    pub records: Vec<serde_json::Value>,
    pub retired: Vec<String>,
    pub converted_dates: BTreeMap<String, BTreeSet<String>>,
}

impl SessionConversion {
    pub fn is_empty(&self) -> bool {
        self.records.is_empty() && self.retired.is_empty() && self.converted_dates.is_empty()
    }
}

/// The conversion of every old session change and added date the workspace
/// still holds.
pub fn convert_legacy_sessions(
    workspace: &serde_json::Value,
    school: &crate::schedule::school_reads::SchoolReads,
) -> Result<SessionConversion, RuleError> {
    use crate::schedule::course_scope::placement_terms;
    use crate::schedule::session_diff::{record_content, Record, Stamp};
    use crate::workspace::contracts::ScheduleOverride;
    use crate::workspace::rows;
    let mut handled = Handled::default();
    let mut layers = BTreeMap::<String, UserEdits>::new();
    for term in placement_terms(workspace) {
        let sessions = CourseSessions::for_term(workspace, school, &term)?;
        for (course, user) in sessions.legacy_layers(&mut handled)? {
            let into = layers
                .entry(course.clone())
                .or_insert_with(|| UserEdits::empty(&course));
            for (target, delta) in &user.changes {
                *into = into.put(*target, delta.clone());
            }
        }
    }
    let mut conversion = SessionConversion {
        converted_dates: handled.dates,
        ..SessionConversion::default()
    };
    for (course, user) in layers {
        for (target, delta) in user.changes {
            let record = Record {
                target,
                delta,
                at: Stamp::default(),
                written: BTreeMap::new(),
            };
            conversion.records.push(record_content(&course, &record)?);
        }
    }
    conversion.retired = rows::all::<ScheduleOverride>(workspace)
        .filter(|row| handled.keys.contains(&row.change.target_key))
        .map(|row| row.meta.id)
        .collect();
    Ok(conversion)
}

impl CourseSessions<'_> {
    /// The old format's changes and added dates as the person's layer, by
    /// course, for every day they touch (the one-time conversion).
    fn legacy_layers(
        &self,
        handled: &mut Handled,
    ) -> Result<BTreeMap<String, UserEdits>, RuleError> {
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
        let links = self.legacy_links();
        let mut merged = BTreeMap::<String, UserEdits>::new();
        for day in days {
            let dates = joined(&links, BTreeSet::from([day]));
            let mut courses = BTreeSet::new();
            for date in &dates {
                courses.extend(self.day_feeds(&date.to_string())?.keys().cloned());
            }
            for course in courses {
                let found = self.course_day(&course, &dates)?;
                let user = self.legacy_user(&course, found, &dates, handled)?;
                let into = merged
                    .entry(course.clone())
                    .or_insert_with(|| UserEdits::empty(&course));
                for (target, delta) in &user.changes {
                    *into = into.put(*target, delta.clone());
                }
            }
        }
        Ok(merged)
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
        let mut user = self.legacy_user(course, day.clone(), dates, &mut Handled::default())?;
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
    /// format make for the course (slotledger `j3nsh5`): what the one-time
    /// conversion writes as records.
    fn legacy_user(
        &self,
        course: &str,
        day: CourseDay,
        dates: &BTreeSet<NaiveDate>,
        handled: &mut Handled,
    ) -> Result<UserEdits, RuleError> {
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
        let mut user = UserEdits::empty(course);
        for (slot, block) in day.added {
            let at = published(slot);
            handled
                .dates
                .entry(course.to_owned())
                .or_default()
                .insert(block.date.clone());
            // The published lesson there, as the person's changes leave it:
            // cancelled where it stood, or not there at all.
            let stays_cancelled = base.standing(at.slot, &moved).is_some_and(|(shown, held)| {
                !held && spans_meet(shown.when, at.slot, &self.periods)
            });
            if stays_cancelled {
                // An added date on a day the calendar cancelled the class
                // marks that session as running.
                targets.insert(block.key.clone(), at);
                user = edit(&base, &user, at, mark_draft(SessionMark::Class)).unwrap_or(user);
                continue;
            }
            match base.extra(&moved, slot) {
                // A free slot, or one the person moved the session away
                // from: a lesson of their own.
                Ok(form) => {
                    targets.insert(block.key.clone(), Target { slot, added: true });
                    let room = Draft {
                        room: Edit::Set(Some(block.room.clone())),
                        ..Draft::default()
                    };
                    user = user.change(&form, room).unwrap_or(user);
                }
                // The course meets there already: the date is that session.
                Err(_) => {
                    targets.insert(block.key.clone(), at);
                }
            }
        }
        for (key, change) in saved {
            let Some(&at) = targets.get(key) else {
                continue;
            };
            if let Some(next) = apply_change(&base, &user, at, change) {
                user = next;
                handled.keys.insert(key.clone());
            }
        }
        Ok(user)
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
