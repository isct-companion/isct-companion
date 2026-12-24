//! The old session format (slotledger `j3nsh5`, `7crxyp`): single-session
//! changes in `scheduleOverrides` and added dates in a course's
//! `extraClasses`. The store converts them to session records once; until it
//! has, a read lays them under the records as the conversion will write them.
//!
//! An old change names its session by the position of the course's meeting,
//! and does not say when the session was published. It is placed where the
//! old format shows it: the meeting at that position now.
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
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// The old records a conversion placed: the session changes by key, and the
/// added dates by course.
#[derive(Default)]
pub(crate) struct Handled {
    pub keys: BTreeSet<String>,
    pub dates: BTreeMap<String, BTreeSet<String>>,
}

/// Where a unit of a converted change comes from: an old session change, by
/// its key, and the field of it whose write time the unit keeps (none for a
/// unit the conversion derives); or a date a course's `extraClasses` added.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Origin {
    Change {
        key: String,
        field: Option<&'static str>,
    },
    Added {
        course: String,
        date: String,
    },
}

/// The origin of each unit of each lesson the old format changes.
pub(crate) type Origins = BTreeMap<Target, BTreeMap<&'static str, Origin>>;

/// An old row as the store holds it, and when each of its units was
/// written, as a merge reads it (`merge::edit_history::written`).
pub type StoredRow = (Value, BTreeMap<String, Value>);

/// The stored rows of the old format, with their write times, so a converted
/// change keeps when the person made it. A row missing here is read from the
/// workspace, without write times.
#[derive(Debug, Default)]
pub struct LegacyRows {
    pub schedule_overrides: Vec<StoredRow>,
    pub course_overrides: Vec<StoredRow>,
}

/// What the one-time conversion of the old session format writes
/// (slotledger `7crxyp`, `j3nsh5`): new session records, the old session
/// rows they now hold, to be deleted, and the added dates they hold, to leave
/// each course's `extraClasses`. A change the conversion cannot place stays
/// as it is and is tried again on the next conversion.
///
/// A record is the same whichever device converts it, and however often: its
/// id comes from the old rows it holds and each of its fields keeps the time
/// the person wrote it there. Converting is no edit of the person's, so an
/// edit another device made since, the removal of the record included, stays
/// the later one.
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
    let mut layers = BTreeMap::<String, (UserEdits, Origins)>::new();
    for term in placement_terms(workspace) {
        let sessions = CourseSessions::for_term(workspace, school, &term)?;
        for (course, (user, origins)) in sessions.legacy_layers(&mut handled)? {
            let (into, from) = layers
                .entry(course.clone())
                .or_insert_with(|| (UserEdits::empty(&course), Origins::new()));
            for (target, delta) in &user.changes {
                *into = into.put(*target, delta.clone());
            }
            for (target, units) in origins {
                from.entry(target).or_default().extend(units);
            }
        }
    }
    let mut conversion = SessionConversion {
        converted_dates: handled.dates,
        ..SessionConversion::default()
    };
    let old = Stored { workspace, stored };
    for (course, (user, origins)) in layers {
        for (target, delta) in user.changes {
            let units = origins.get(&target).cloned().unwrap_or_default();
            conversion
                .records
                .push(old.record(&course, target, delta, &units)?);
        }
    }
    conversion.retired = rows::all::<ScheduleOverride>(workspace)
        .filter(|row| handled.keys.contains(&row.change.target_key))
        .map(|row| row.meta.id)
        .collect();
    Ok(conversion)
}

/// The old rows a conversion reads its records' ids and write times from.
struct Stored<'a> {
    workspace: &'a Value,
    stored: &'a LegacyRows,
}

impl Stored<'_> {
    /// The live old row of the session change `key`, and its write times.
    fn change(&self, key: &str) -> Option<(&Value, Option<&BTreeMap<String, Value>>)> {
        let live = |row: &Value| {
            row["targetKey"].as_str() == Some(key) && crate::workspace::records::not_deleted(row)
        };
        let stored = self.stored.schedule_overrides.iter();
        let view = self.workspace["scheduleOverrides"].as_array();
        stored
            .clone()
            .find(|(row, _)| live(row))
            .map(|(row, at)| (row, Some(at)))
            .or_else(|| {
                view.into_iter()
                    .flatten()
                    .find(|row| live(row))
                    .map(|row| (row, None))
            })
    }

    /// The course's own overlay row, which lists its added dates, and its
    /// write times.
    fn overlay(&self, course: &str) -> Option<&StoredRow> {
        self.stored.course_overrides.iter().find(|(row, _)| {
            row["courseId"].as_str() == Some(course) && crate::workspace::records::not_deleted(row)
        })
    }

    /// What names the old input `origin` everywhere: its row's id, and the
    /// date of an added one.
    fn identity(&self, origin: &Origin) -> String {
        let id = |row: Option<&Value>| row.and_then(|row| row["id"].as_str()).map(str::to_owned);
        match origin {
            Origin::Change { key, .. } => format!(
                "schedule_overrides/{}",
                id(self.change(key).map(|(row, _)| row)).unwrap_or_else(|| key.clone())
            ),
            Origin::Added { course, date } => format!(
                "course_overrides/{}/{date}",
                id(self.overlay(course).map(|(row, _)| row)).unwrap_or_else(|| course.clone())
            ),
        }
    }

    /// When the person wrote what `origin` gave the unit, and the old row:
    /// the field's own time in that row, or the row's latest write. None for
    /// a row whose write times this device does not hold.
    fn written(&self, origin: &Origin) -> Option<(Value, &Value)> {
        let (row, times, unit) = match origin {
            Origin::Change { key, field } => {
                let (row, times) = self.change(key)?;
                (row, times?, field.map(str::to_owned))
            }
            Origin::Added { course, date } => {
                let (row, times) = self.overlay(course)?;
                (row, times, Some(format!("extraClasses/{date}")))
            }
        };
        let at = unit
            .and_then(|unit| times.get(&unit).cloned())
            .or_else(|| {
                times
                    .values()
                    .max_by(|a, b| order(a).cmp(&order(b)))
                    .cloned()
            })?;
        Some((at, row))
    }

    /// The converted record of the person's change `delta` to `target`.
    fn record(
        &self,
        course: &str,
        target: Target,
        delta: Delta,
        units: &BTreeMap<&'static str, Origin>,
    ) -> Result<Value, RuleError> {
        use crate::schedule::session_diff::{record_content, Record, Stamp};
        let record = Record {
            target,
            delta,
            at: Stamp::default(),
            written: BTreeMap::new(),
        };
        let mut row = record_content(course, &record)?;
        let mut fields = serde_json::Map::new();
        let mut edited: Option<(Value, &Value)> = None;
        for unit in Delta::units().filter(|unit| record.delta.has_unit(unit)) {
            let Some((at, from)) = units.get(unit).and_then(|origin| self.written(origin)) else {
                continue;
            };
            if edited
                .as_ref()
                .is_none_or(|(latest, _)| order(&at) > order(latest))
            {
                edited = Some((at.clone(), from));
            }
            fields.insert(unit.into(), at);
        }
        // The lesson the record names was the old change's from the start.
        if let Some((at, _)) = &edited {
            for unit in ["courseId", "target", "nearby"] {
                if row.get(unit).is_some() && !fields.contains_key(unit) {
                    fields.insert(unit.into(), at.clone());
                }
            }
        }
        let sources: BTreeSet<String> =
            units.values().map(|origin| self.identity(origin)).collect();
        let hash = crate::workspace::versions::content_hash(&json!([
            "session-record",
            course,
            target,
            sources
        ]))?;
        row["id"] = format!(
            "{}-{}-{}-{}-{}",
            &hash[0..8],
            &hash[8..12],
            &hash[12..16],
            &hash[16..20],
            &hash[20..32]
        )
        .into();
        let (updated_at, updated_by) = edited
            .as_ref()
            .map(|(_, from)| (from["updatedAt"].clone(), from["updatedBy"].clone()))
            .unwrap_or_else(|| ("1970-01-01T00:00:00Z".into(), "".into()));
        row["updatedAt"] = updated_at;
        row["updatedBy"] = updated_by;
        row["rev"] = 1.into();
        row["source"] = json!({"provider": "manual"});
        row["history"] = json!({"rev": 1, "fields": fields});
        Ok(row)
    }
}

/// A stored write time, as the clock orders it.
fn order(at: &Value) -> (i64, u64, &str) {
    (
        at[0].as_i64().unwrap_or_default(),
        at[1].as_u64().unwrap_or_default(),
        at[2].as_str().unwrap_or_default(),
    )
}

/// Notes `origin` as where every unit of the lesson `at` came from that
/// differs between `before` and `after`.
fn note(
    origins: &mut Origins,
    before: &UserEdits,
    after: &UserEdits,
    at: Target,
    origin: impl Fn(&str) -> Origin,
) {
    let was = before.changes.get(&at).cloned().unwrap_or_default();
    let now = after.changes.get(&at).cloned().unwrap_or_default();
    for unit in Delta::units() {
        let (mut a, mut b) = (Delta::default(), Delta::default());
        a.copy_unit(unit, &was);
        b.copy_unit(unit, &now);
        if a != b {
            origins.entry(at).or_default().insert(unit, origin(unit));
        }
    }
}

/// The field of an old session change a unit of the person's layer holds;
/// none for one the conversion derives.
fn old_field(unit: &str) -> Option<&'static str> {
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
    /// course, with where each unit came from (the one-time conversion).
    /// Each course is read over the whole term, as a write reads it, so a
    /// converted change records the lessons either side of it in the term.
    fn legacy_layers(
        &self,
        handled: &mut Handled,
    ) -> Result<BTreeMap<String, (UserEdits, Origins)>, RuleError> {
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
        courses.extend(
            self.changes
                .keys()
                .filter_map(|key| self.legacy_running(key)?.course_id),
        );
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
    /// format make for the course (slotledger `j3nsh5`): what the one-time
    /// conversion writes as records, and where each of their units came
    /// from.
    fn legacy_user(
        &self,
        course: &str,
        day: CourseDay,
        dates: &BTreeSet<NaiveDate>,
        handled: &mut Handled,
    ) -> Result<(UserEdits, Origins), RuleError> {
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
        let mut origins = Origins::new();
        // A weekly session the old format drew only because a change marked
        // it as running, on a day teaching another weekday's timetable.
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
            let next = user
                .change(&form, room(&block.room))
                .unwrap_or_else(|_| user.clone());
            let origin = |_: &str| Origin::Change {
                key: (*key).clone(),
                field: Some("mark"),
            };
            note(&mut origins, &user, &next, at, origin);
            user = next;
            targets.insert((*key).clone(), at);
        }
        for (slot, block) in day.added {
            let at = published(slot);
            handled
                .dates
                .entry(course.to_owned())
                .or_default()
                .insert(block.date.clone());
            let origin = |_: &str| Origin::Added {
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
                let next = edit(&base, &user, at, mark_draft(SessionMark::Class))
                    .unwrap_or_else(|_| user.clone());
                note(&mut origins, &user, &next, at, origin);
                user = next;
                continue;
            }
            match own(slot) {
                Some(form) => {
                    let mine = Target { slot, added: true };
                    targets.insert(block.key.clone(), mine);
                    let next = user
                        .change(&form, room(&block.room))
                        .unwrap_or_else(|_| user.clone());
                    note(&mut origins, &user, &next, mine, origin);
                    user = next;
                }
                // The course meets there already: the date is that session.
                None => {
                    targets.insert(block.key.clone(), at);
                }
            }
        }
        for (key, change) in saved {
            let Some(&at) = targets.get(key) else {
                continue;
            };
            if let Some(next) = apply_change(&base, &user, at, change) {
                let origin = |unit: &str| Origin::Change {
                    key: key.clone(),
                    field: old_field(unit),
                };
                note(&mut origins, &user, &next, at, origin);
                user = next;
                handled.keys.insert(key.clone());
            }
        }
        Ok((user, origins))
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
