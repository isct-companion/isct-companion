//! A day's class sessions and published exams through the layered resolver
//! (`schedule::session_diff`, slotledger `kgtded`): the school's sources and the
//! exam timetable are the published layer, the person's stored changes and
//! added class dates are their layer, and the resolver keeps one session per
//! course and time slot. Stored records keep their present keys; this module
//! reads them into the layers and draws the result with the keys they name.
use super::contracts::{Occurrence, OccurrenceKind, SessionMark};
use super::sessions::{key_date, weekly_session, CourseSessions};
use crate::error::RuleError;
use crate::schedule::exams::ExamView;
use crate::schedule::session_diff::{
    Availability, Base, Draft, Edit, EditRef, Exam, Feed, Input, Lesson, Published, Slot, Source,
    Target, Time, UserEdits,
};
use crate::workspace::contracts::ScheduleChange;
use crate::workspace::dates::parse_civil_date;
use crate::workspace::periods::canonical_clock;
use chrono::NaiveTime;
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
    use crate::schedule::exams::published_sessions_by_date;
    use crate::schedule::session_diff::{record_content, Record, Stamp};
    use crate::workspace::contracts::ScheduleOverride;
    use crate::workspace::rows;
    let mut handled = Handled::default();
    let mut layers = BTreeMap::<String, UserEdits>::new();
    for term in placement_terms(workspace) {
        let sessions = CourseSessions::new(workspace, &school.rooms, &term)?;
        let published: Vec<ExamView> =
            published_sessions_by_date(workspace, school, &term, |_| true)
                .into_values()
                .flatten()
                .collect();
        for (course, user) in sessions.legacy_layers(&published, &mut handled)? {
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

/// What one course brings to the dates read: published rows, the blocks they
/// are drawn from, and the person's records.
#[derive(Clone, Default)]
struct CourseDay {
    feeds: Vec<Feed>,
    /// Each published block and its slot; two sources can give one slot.
    drawn: Vec<(Slot, Occurrence)>,
    /// Blocks of the class dates the person added, by their slot.
    added: Vec<(Slot, Occurrence)>,
}

impl CourseSessions<'_> {
    /// The term's class sessions and the published exams on `date`, one per
    /// course and time slot.
    pub(super) fn resolved_on(
        &self,
        date: &str,
        published: &[ExamView],
    ) -> Result<Vec<Occurrence>, RuleError> {
        // A lesson the person moved here is read at its own date, with the
        // rest of that day's sessions, so its course's layers are whole.
        let mut dates = BTreeSet::from([date.to_string()]);
        dates.extend(self.moved_into.get(date).into_iter().flatten().cloned());
        dates.extend(
            self.moved
                .get(date)
                .into_iter()
                .flatten()
                .filter_map(|key| key_date(key).map(str::to_string)),
        );
        let mut courses = BTreeMap::<String, CourseDay>::new();
        for day in &dates {
            self.published_on(day, published, &mut courses)?;
        }
        // A course whose only lesson that day is one the person added.
        for (course, user) in &self.layers {
            let added_here = user
                .changes
                .keys()
                .any(|key| key.added && dates.contains(&key.slot.date.to_string()));
            if added_here {
                courses.entry(course.clone()).or_default();
            }
        }
        let mut resolved = Vec::new();
        for (course, day) in courses {
            let none = UserEdits::empty(&course);
            let records = self.layers.get(&course).unwrap_or(&none);
            // Old changes not yet converted (a copy merged a moment ago) are
            // read as the conversion will write them, under the records.
            let legacy = !day.added.is_empty()
                || self
                    .changes
                    .keys()
                    .any(|key| key_date(key).is_some_and(|d| dates.contains(d)));
            let user = if legacy {
                let mut user =
                    self.legacy_user(&course, day.clone(), &dates, &mut Handled::default())?;
                // Field by field: what a record says wins, the rest of the old
                // change stands.
                for (target, delta) in &records.changes {
                    let mut merged = user.changes.get(target).cloned().unwrap_or_default();
                    for unit in crate::schedule::session_diff::Delta::units() {
                        if delta.has_unit(unit) {
                            merged.copy_unit(unit, delta);
                        }
                    }
                    user = user.put(*target, merged);
                }
                user
            } else {
                records.clone()
            };
            resolved.extend(self.resolve_course(&course, day, date, &user)?);
        }
        Ok(resolved)
    }

    /// The old format's changes and added dates as the person's layer, by
    /// course, for every day they touch (the one-time conversion).
    pub(crate) fn legacy_layers(
        &self,
        published: &[ExamView],
        handled: &mut Handled,
    ) -> Result<BTreeMap<String, UserEdits>, RuleError> {
        let mut days = BTreeSet::new();
        for (key, change) in &self.changes {
            days.extend(key_date(key).map(str::to_string));
            days.extend(change.session_date().map(str::to_string));
        }
        for course in &self.courses {
            days.extend(course.extra_classes().iter().cloned());
        }
        let mut merged = BTreeMap::<String, UserEdits>::new();
        for date in &days {
            let mut dates = BTreeSet::from([date.clone()]);
            dates.extend(
                self.moved
                    .get(date)
                    .into_iter()
                    .flatten()
                    .filter_map(|key| key_date(key).map(str::to_string)),
            );
            let mut courses = BTreeMap::<String, CourseDay>::new();
            for day in &dates {
                self.published_on(day, published, &mut courses)?;
            }
            for (course, day) in courses {
                let user = self.legacy_user(&course, day, &dates, handled)?;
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

    fn published_on(
        &self,
        date: &str,
        published: &[ExamView],
        courses: &mut BTreeMap<String, CourseDay>,
    ) -> Result<(), RuleError> {
        let exams: Vec<(Slot, Occurrence, &ExamView)> = published
            .iter()
            .filter(|exam| exam.date == date)
            .filter_map(|exam| {
                let block = super::day::published_block(exam)?;
                Some((block_slot(&block)?, block, exam))
            })
            .collect();
        for block in self.sources(date, None)? {
            let Some(course) = block.course_id.clone() else {
                continue;
            };
            let Some(slot) = block_slot(&block) else {
                continue;
            };
            let day = courses.entry(course.clone()).or_default();
            if block.key.contains("-extra-") {
                day.added.push((slot, block));
                continue;
            }
            let cancelled = block.cancelled == Some(true);
            day.feeds.push(Feed {
                source: Source::Derived,
                slot,
                facts: Some(Published {
                    room: Input::Value(Some(block.room.clone())),
                    mark: Input::Value(if cancelled {
                        SessionMark::Cancelled
                    } else {
                        SessionMark::Class
                    }),
                    ..Published::default()
                }),
            });
            // `approach/calendar-actual-dates`: the exam timetable states what
            // the course does that day, so it cancels the course's weekly
            // sessions at other times. Like any published state, the person's
            // own mark on the session outranks it; their other changes (a
            // room, a time on the same day) keep it cancelled.
            let replaced = weekly_session(&block.key)
                && exams.iter().any(|(exam_slot, _, exam)| {
                    exam.replaced_course() == Some(course.as_str()) && !same_time(*exam_slot, slot)
                });
            if replaced {
                day.feeds.push(Feed {
                    source: Source::Subscription,
                    slot,
                    facts: Some(Published {
                        mark: Input::Value(SessionMark::Cancelled),
                        ..Published::default()
                    }),
                });
            }
            day.drawn.push((slot, block));
        }
        for (slot, block, exam) in exams {
            let Some(course) = block.course_id.clone() else {
                continue;
            };
            let day = courses.entry(course).or_default();
            let mark = if block.cancelled == Some(true) {
                SessionMark::Cancelled
            } else {
                match exam.kind.as_str() {
                    "class" => SessionMark::Class,
                    "quiz" => SessionMark::Quiz,
                    _ => SessionMark::Exam,
                }
            };
            day.feeds.push(Feed {
                source: Source::Subscription,
                slot,
                facts: Some(Published {
                    room: Input::Value(Some(block.room.clone())),
                    mark: Input::Value(mark),
                    exam: Input::Value(Some(Exam {
                        date: None,
                        time: Some(slot.time),
                        room: Some(block.room.clone()),
                    })),
                    ..Published::default()
                }),
            });
            day.drawn.push((slot, block));
        }
        Ok(())
    }

    /// The course's lessons on `date` with the person's layer `user` over
    /// them. A published lesson is drawn from its block: the exam
    /// timetable's row over a weekly session, so its key is the one an edit
    /// writes to; one the person added, as the course on that day.
    fn resolve_course(
        &self,
        course: &str,
        day: CourseDay,
        date: &str,
        user: &UserEdits,
    ) -> Result<Vec<Occurrence>, RuleError> {
        let base = Base::fold(course, &self.periods, Availability::Complete, day.feeds)?;
        let mut drawn = BTreeMap::<Target, (bool, Occurrence)>::new();
        for (slot, block) in day.drawn {
            let at = Target {
                slot: base.canonical(slot),
                added: false,
            };
            let rank = !block.key.contains("-weekly-");
            if drawn.get(&at).is_none_or(|(held, _)| rank && !*held) {
                drawn.insert(at, (rank, block));
            }
        }
        let agenda = base.resolve(user)?;
        let mut resolved = Vec::new();
        for session in agenda.sessions {
            let shown = &session.shown;
            if shown.when.date.to_string() != date {
                continue;
            }
            let reference = &session.reference;
            let at = if reference.added {
                reference.target()
            } else {
                Target {
                    slot: base.canonical(reference.original),
                    added: false,
                }
            };
            let template = match drawn.get(&at) {
                Some((_, block)) => block.clone(),
                None if at.added => match self.added_block(course, at, user) {
                    Some(block) => block,
                    None => continue,
                },
                None => continue,
            };
            let mut block = template;
            draw(&mut block, shown, &self.periods)?;
            if user.changes.contains_key(&at) {
                block.overridden = Some(true);
            }
            resolved.push(block);
        }
        Ok(resolved)
    }

    /// The block a lesson the person added is drawn from: the course on its
    /// day, under `<course>-extra-<date>`, with the record's id in the key
    /// when the person added more than one lesson of the course that day.
    fn added_block(&self, course: &str, at: Target, user: &UserEdits) -> Option<Occurrence> {
        let course = self.courses.iter().find(|row| row.meta.id == course)?;
        let date = at.slot.date.to_string();
        let same_day = user
            .changes
            .keys()
            .filter(|key| key.added && key.slot.date == at.slot.date)
            .count();
        let key = if same_day > 1 {
            let id = user
                .records()
                .iter()
                .find(|(_, record)| record.target == at)
                .map(|(id, _)| id.as_str())?;
            format!("{}-extra-{id}-{date}", course.meta.id)
        } else {
            format!("{}-extra-{date}", course.meta.id)
        };
        let (start, end) = (String::new(), String::new());
        Some(super::courses::course_occurrence(
            course,
            key,
            &date,
            crate::rooms::RoomText::typed(""),
            (start, end),
        ))
    }

    /// The person's layer the stored changes and added dates of the old
    /// format make for the course (slotledger `j3nsh5`): what the one-time
    /// conversion writes as records.
    fn legacy_user(
        &self,
        course: &str,
        day: CourseDay,
        dates: &BTreeSet<String>,
        handled: &mut Handled,
    ) -> Result<UserEdits, RuleError> {
        let base = Base::fold(course, &self.periods, Availability::Complete, day.feeds)?;
        let published = |slot: Slot| Target {
            slot: base.canonical(slot),
            added: false,
        };
        let mut targets = BTreeMap::<String, Target>::new();
        for (slot, block) in &day.drawn {
            targets.insert(block.key.clone(), published(*slot));
        }
        // The changes in the order they were saved, so each field holds the
        // person's latest word on it, as a synced record does.
        let mut saved: Vec<(&String, &ScheduleChange)> = self
            .changes
            .iter()
            .filter(|(key, _)| key_date(key).is_some_and(|d| dates.contains(d)))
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

fn edit(base: &Base, user: &UserEdits, at: Target, draft: Draft) -> Result<UserEdits, RuleError> {
    let form = base.open(user, &reference(base, at))?;
    user.change(&form, draft)
}

fn mark_draft(mark: SessionMark) -> Draft {
    Draft {
        mark: Edit::Set(mark),
        ..Draft::default()
    }
}

/// The person's stored `change` to the session at `at`, in their layer. None
/// when it cannot be read there; the agenda then shows the session as
/// published, as it did a change it could not read.
fn reference(base: &Base, at: Target) -> EditRef {
    EditRef {
        course: base.course().into(),
        original: at.slot,
        added: at.added,
    }
}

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

fn clock_time(start: Option<&str>, end: Option<&str>) -> Option<Time> {
    let parse = |raw: &str| NaiveTime::parse_from_str(&canonical_clock(raw)?, "%H:%M").ok();
    Some(Time::Clock {
        start: parse(start?)?,
        end: parse(end?)?,
    })
}

/// The slot an agenda block holds.
fn block_slot(block: &Occurrence) -> Option<Slot> {
    Some(Slot {
        date: parse_civil_date(&block.date).ok()?,
        time: clock_time(Some(&block.start_time), Some(&block.end_time))?,
    })
}

/// Whether two slots share time, each read through the teaching clock.
fn spans_meet(a: Slot, b: Slot, periods: &[crate::workspace::periods::TeachingPeriod]) -> bool {
    match (a.span(periods), b.span(periods)) {
        (Ok(a), Ok(b)) => a.0 == b.0 && a.1 < b.2 && b.1 < a.2,
        _ => false,
    }
}

fn same_time(a: Slot, b: Slot) -> bool {
    let span = |slot: Slot| match slot.time {
        Time::Clock { start, end } => Some((slot.date, start, end)),
        Time::Periods(_) => None,
    };
    matches!((span(a), span(b)), (Some(a), Some(b)) if a.0 == b.0 && a.1 < b.2 && b.1 < a.2)
}

/// Puts the resolved session on its block: its date and time, room, title
/// and state.
fn draw(
    block: &mut Occurrence,
    shown: &Lesson,
    periods: &[crate::workspace::periods::TeachingPeriod],
) -> Result<(), RuleError> {
    let (date, start, end) = shown.when.span(periods)?;
    let date = date.to_string();
    if date != block.date {
        block.date = date;
    }
    block.start_time = start.format("%H:%M").to_string();
    block.end_time = end.format("%H:%M").to_string();
    if let Some(room) = shown.room.as_deref().filter(|room| *room != block.room) {
        block.room = room.into();
        block.room_label = room.into();
        block.room_place = None;
    }
    if let Some(title) = &shown.title {
        block.title.clone_from(title);
    }
    match shown.mark {
        SessionMark::Cancelled => block.cancelled = Some(true),
        SessionMark::Exam | SessionMark::Quiz => {
            block.kind = OccurrenceKind::Exam;
            block.cancelled = None;
            block.quiz = (shown.mark == SessionMark::Quiz).then_some(true);
        }
        SessionMark::Class => {
            block.kind = OccurrenceKind::Course;
            block.cancelled = None;
            block.quiz = None;
        }
    }
    Ok(())
}

/// One change of the person's to a class session, as the calendar, the exam
/// form and the course page ask for it.
#[derive(Clone, Debug)]
pub enum SessionChange {
    Mark(SessionMark),
    /// Takes the mark and the exam's own date, time and room away: the
    /// lesson follows the published one again.
    Unmark,
    Room(String),
    Exam(crate::schedule::exams::ExamCorrection),
}

/// What a change to a course's sessions stores (slotledger `ftq4h5`): the
/// course's records before it and after it. An undo puts `before` back.
#[derive(Clone, Debug)]
pub struct SessionWrite {
    pub course: String,
    pub before: UserEdits,
    pub after: UserEdits,
}

/// The records a session write stores: each with its id, or none for a new
/// one the store gives an id; and the ids of the records it deletes.
pub type RecordWrites = (Vec<(Option<String>, serde_json::Value)>, Vec<String>);

impl SessionWrite {
    pub fn writes(&self) -> Result<RecordWrites, RuleError> {
        use crate::schedule::session_diff::record_content;
        let content = |user: &UserEdits, id: &str| {
            user.records()
                .get(id)
                .map(|record| (record.target, record.delta.clone()))
        };
        let mut put = Vec::new();
        for (id, record) in self.after.records() {
            if content(&self.before, id) == Some((record.target, record.delta.clone())) {
                continue;
            }
            let stored = self.before.records().contains_key(id).then(|| id.clone());
            put.push((stored, record_content(&self.course, record)?));
        }
        let delete = self
            .before
            .records()
            .keys()
            .filter(|id| !self.after.records().contains_key(*id))
            .cloned()
            .collect();
        Ok((put, delete))
    }
}

/// The person's layer of `course` as the workspace stores it.
pub fn person_layer(workspace: &serde_json::Value, course: &str) -> UserEdits {
    crate::schedule::session_diff::layers(super::sessions::records(workspace))
        .remove(course)
        .unwrap_or_else(|| UserEdits::empty(course))
}

/// The person's `change` to the class session `key` names.
pub fn session_write(
    workspace: &serde_json::Value,
    school: &crate::schedule::school_reads::SchoolReads,
    key: &str,
    change: SessionChange,
) -> Result<SessionWrite, RuleError> {
    let date = key_date(key).ok_or_else(no_class)?;
    let (course, base, at) = locate_in(workspace, school, key, date, None)?.ok_or_else(no_class)?;
    let user = person_layer(workspace, &course);
    let after = change_lesson(&base, &user, at, change)?;
    Ok(SessionWrite {
        course,
        before: user,
        after,
    })
}

/// The class-days editor's draft for one course in one write (slotledger
/// `3eb157`): the dates it adds become lessons of the person's own, or mark
/// a session the calendar cancelled that day as running; the added lessons
/// it takes away go; then each session gets its mark, the ones just added
/// included.
pub fn class_days_write(
    workspace: &serde_json::Value,
    school: &crate::schedule::school_reads::SchoolReads,
    course_id: &str,
    draft: &crate::schedule::lesson_plan::ClassDayDraft,
) -> Result<SessionWrite, RuleError> {
    let before = person_layer(workspace, course_id);
    let mut user = before.clone();
    for date in &draft.remove {
        let day = parse_civil_date(date)?;
        let gone: Vec<Target> = user
            .changes
            .keys()
            .filter(|key| key.added && key.slot.date == day)
            .copied()
            .collect();
        for target in gone {
            user = user.put(target, Default::default());
        }
    }
    for date in &draft.add {
        let (base, block) = course_day(workspace, school, course_id, date)?;
        let block = block.ok_or_else(|| {
            RuleError::InvalidInput("the course has no class time that weekday".into())
        })?;
        let slot = block_slot(&block).ok_or_else(no_class)?;
        let at = Target {
            slot: base.canonical(slot),
            added: false,
        };
        let cancelled_here = base.standing(at.slot, &user).is_some_and(|(shown, held)| {
            !held && spans_meet(shown.when, at.slot, base_clock(&base))
        });
        user = if cancelled_here {
            change_lesson(&base, &user, at, SessionChange::Mark(SessionMark::Class))?
        } else {
            let form = base.extra(&user, slot)?;
            let room = Draft {
                room: Edit::Set(Some(block.room.clone()).filter(|room| !room.is_empty())),
                ..Draft::default()
            };
            user.change(&form, room)?
        };
    }
    for mark in &draft.marks {
        let date = key_date(&mark.key).ok_or_else(no_class)?;
        let (_, base, at) =
            locate_in(workspace, school, &mark.key, date, Some(&user))?.ok_or_else(no_class)?;
        user = change_lesson(&base, &user, at, SessionChange::Mark(mark.mark))?;
    }
    Ok(SessionWrite {
        course: course_id.to_owned(),
        before,
        after: user,
    })
}

fn no_class() -> RuleError {
    RuleError::InvalidInput("Choose a class session.".into())
}

fn base_clock(base: &Base) -> &[crate::workspace::periods::TeachingPeriod] {
    base.clock()
}

/// The course's published lessons on `date`, and the block of its usual
/// class that weekday (or its first meeting), where an added date is drawn.
fn course_day(
    workspace: &serde_json::Value,
    school: &crate::schedule::school_reads::SchoolReads,
    course_id: &str,
    date: &str,
) -> Result<(Base, Option<Occurrence>), RuleError> {
    use crate::schedule::course_scope::placement_terms;
    use crate::schedule::exams::published_sessions_by_date;
    for term in placement_terms(workspace) {
        let sessions = CourseSessions::new(workspace, &school.rooms, &term)?;
        if !sessions
            .range
            .as_ref()
            .is_some_and(|range| range.contains(date))
        {
            continue;
        }
        let Some(course) = sessions.courses.iter().find(|row| row.meta.id == course_id) else {
            continue;
        };
        let published: Vec<ExamView> =
            published_sessions_by_date(workspace, school, &term, |exam| exam.date == date)
                .into_values()
                .flatten()
                .collect();
        let mut courses = BTreeMap::<String, CourseDay>::new();
        sessions.published_on(date, &published, &mut courses)?;
        let feeds = courses
            .remove(course_id)
            .map(|day| day.feeds)
            .unwrap_or_default();
        let base = Base::fold(course_id, &sessions.periods, Availability::Complete, feeds)?;
        let weekday = crate::workspace::dates::weekday(date)?;
        let usual = course
            .meetings
            .iter()
            .find(|meeting| meeting.days.contains(&weekday))
            .or_else(|| course.meetings.first());
        let key = format!("{course_id}-extra-{date}");
        let block = usual.and_then(|meeting| {
            super::courses::meeting_occurrence(
                course,
                meeting,
                key,
                date,
                sessions.rooms,
                &sessions.periods,
            )
        });
        return Ok((base, block));
    }
    Err(RuleError::InvalidInput(
        "the date is outside the course's quarters".into(),
    ))
}

/// The course, its published lessons and the lesson `key` names, over the
/// person's layer `user` (theirs as stored when none).
fn locate_in(
    workspace: &serde_json::Value,
    school: &crate::schedule::school_reads::SchoolReads,
    key: &str,
    date: &str,
    user: Option<&UserEdits>,
) -> Result<Option<(String, Base, Target)>, RuleError> {
    use crate::schedule::course_scope::placement_terms;
    use crate::schedule::exams::published_sessions_by_date;
    for term in placement_terms(workspace) {
        let sessions = CourseSessions::new(workspace, &school.rooms, &term)?;
        let published: Vec<ExamView> =
            published_sessions_by_date(workspace, school, &term, |exam| exam.date == date)
                .into_values()
                .flatten()
                .collect();
        if let Some(found) = sessions.locate(key, date, &published, user)? {
            return Ok(Some(found));
        }
    }
    Ok(None)
}

/// One change to the lesson `at` of the person's layer.
fn change_lesson(
    base: &Base,
    user: &UserEdits,
    at: Target,
    change: SessionChange,
) -> Result<UserEdits, RuleError> {
    let form = base.open(user, &reference(base, at))?;
    let shown_mark = user
        .changes
        .get(&at)
        .and_then(|d| d.mark.as_ref().map(|mark| mark.mine))
        .or_else(|| base.get(at.slot).filter(|_| !at.added).map(|l| l.mark))
        .unwrap_or(SessionMark::Class);
    let draft = match change {
        SessionChange::Mark(mark) => mark_draft(mark),
        SessionChange::Unmark => Draft {
            mark: Edit::Follow,
            exam: Edit::Follow,
            ..Draft::default()
        },
        SessionChange::Room(room) => {
            // An exam or a quiz has a room of its own (`Exam`).
            if matches!(shown_mark, SessionMark::Exam | SessionMark::Quiz) {
                return Err(no_class());
            }
            let room = room.trim().to_owned();
            Draft {
                room: if room.is_empty() {
                    Edit::Follow
                } else {
                    Edit::Set(Some(room))
                },
                ..Draft::default()
            }
        }
        SessionChange::Exam(correction) => {
            // Only a lesson marked as an exam or a quiz has an exam's own
            // date, time and room.
            if !matches!(shown_mark, SessionMark::Exam | SessionMark::Quiz) {
                return Err(RuleError::ExamUnavailable);
            }
            let filled = |value: Option<String>| {
                value
                    .map(|value| value.trim().to_owned())
                    .filter(|value| !value.is_empty())
            };
            let date = filled(correction.date)
                .map(|date| parse_civil_date(&date))
                .transpose()?
                .filter(|day| *day != at.slot.date);
            let time = match (filled(correction.start_time), filled(correction.end_time)) {
                (None, None) => None,
                (Some(start), Some(end)) => {
                    Some(clock_time(Some(&start), Some(&end)).ok_or_else(|| {
                        RuleError::InvalidInput("Enter a valid start and end time.".into())
                    })?)
                }
                _ => {
                    return Err(RuleError::InvalidInput(
                        "Enter both a start and an end time.".into(),
                    ))
                }
            };
            let exam = Exam {
                date,
                time,
                room: filled(correction.room),
            };
            let empty = Exam {
                date: None,
                time: None,
                room: None,
            };
            Draft {
                exam: if exam == empty {
                    Edit::Follow
                } else {
                    Edit::Set(Some(exam))
                },
                ..Draft::default()
            }
        }
    };
    user.change(&form, draft)
}

/// Puts back what a session write changed, refused when a later change
/// touched the same lesson.
pub fn session_undo(
    workspace: &serde_json::Value,
    done: &SessionWrite,
) -> Result<SessionWrite, RuleError> {
    let current = person_layer(workspace, &done.course);
    let after = current.undo(&done.before, &done.after)?;
    Ok(SessionWrite {
        course: done.course.clone(),
        before: current,
        after,
    })
}

impl CourseSessions<'_> {
    /// The course, its published lessons and the lesson the session `key`
    /// names on `date`: a published block's, or one the person added
    /// (`<course>-extra-[<record>-]<date>`).
    fn locate(
        &self,
        key: &str,
        date: &str,
        published: &[ExamView],
        layer: Option<&UserEdits>,
    ) -> Result<Option<(String, Base, Target)>, RuleError> {
        let mut courses = BTreeMap::<String, CourseDay>::new();
        self.published_on(date, published, &mut courses)?;
        let added = key
            .strip_suffix(date)
            .and_then(|rest| rest.strip_suffix('-'))
            .and_then(|rest| match rest.strip_suffix("-extra") {
                Some(course) => Some((course, "")),
                None => rest.split_once("-extra-"),
            });
        if let Some((course, _)) = added {
            courses.entry(course.to_owned()).or_default();
        }
        for (course, day) in courses {
            let base = Base::fold(
                &course,
                &self.periods,
                Availability::Complete,
                day.feeds.clone(),
            )?;
            if let Some((slot, _)) = day.drawn.iter().find(|(_, block)| block.key == key) {
                let at = Target {
                    slot: base.canonical(*slot),
                    added: false,
                };
                return Ok(Some((course, base, at)));
            }
            let Some((owner, record)) = added.filter(|(owner, _)| *owner == course) else {
                continue;
            };
            let stored = person_layer(self.workspace, owner);
            let user = layer
                .filter(|user| user.course() == owner)
                .unwrap_or(&stored);
            let mine: Vec<(&String, Target)> = user
                .records()
                .iter()
                .filter(|(_, r)| r.target.added && r.target.slot.date.to_string() == date)
                .map(|(id, r)| (id, r.target))
                .collect();
            let found = match record {
                "" => match mine.as_slice() {
                    [(_, at)] => Some(*at),
                    _ => None,
                },
                id => mine
                    .iter()
                    .find(|(own, _)| own.as_str() == id)
                    .map(|(_, at)| *at),
            };
            if let Some(at) = found {
                return Ok(Some((course, base, at)));
            }
        }
        Ok(None)
    }
}

/// The room the person gave the class session `key` names for that day
/// only, if they gave one.
pub fn own_room(
    workspace: &serde_json::Value,
    rooms: &crate::rooms::Rooms,
    key: &str,
) -> Option<String> {
    use crate::schedule::course_scope::placement_terms;
    let date = key_date(key)?;
    for term in placement_terms(workspace) {
        let Ok(sessions) = CourseSessions::new(workspace, rooms, &term) else {
            continue;
        };
        if let Ok(Some((course, _, at))) = sessions.locate(key, date, &[], None) {
            let user = person_layer(workspace, &course);
            return user.changes.get(&at)?.room.as_ref()?.mine.clone();
        }
    }
    None
}

impl CourseSessions<'_> {
    /// The days a lesson the person marked as an exam or a quiz shows on:
    /// from their records, and from the old changes not yet converted.
    pub(crate) fn marked_exam_days(&self) -> BTreeSet<String> {
        let mut days = BTreeSet::new();
        for user in self.layers.values() {
            for (target, d) in &user.changes {
                let marked = d
                    .mark
                    .as_ref()
                    .is_some_and(|mark| matches!(mark.mine, SessionMark::Exam | SessionMark::Quiz));
                if !marked {
                    continue;
                }
                let exam_day = d
                    .exam
                    .as_ref()
                    .and_then(|e| e.mine.as_ref())
                    .and_then(|e| e.date);
                let moved = d.when.as_ref().map(|when| when.mine.date);
                days.insert(exam_day.or(moved).unwrap_or(target.slot.date).to_string());
            }
        }
        // An old change not yet converted may mark a lesson or move one a
        // record marks: every day it names is looked at.
        for (key, change) in &self.changes {
            days.extend(change.session_date().map(str::to_string));
            days.extend(key_date(key).map(str::to_string));
        }
        days
    }
}

/// A lesson the person's records change, as readers outside the agenda need
/// it: its course, the day it was published on, the day it shows on, and
/// whether the person gave it a room of its own.
pub(crate) struct RecordedLesson {
    pub course: String,
    pub from: chrono::NaiveDate,
    pub shown: chrono::NaiveDate,
    pub room: bool,
}

/// Every lesson the person's session records change.
pub(crate) fn recorded_lessons(workspace: &serde_json::Value) -> Vec<RecordedLesson> {
    let layers = crate::schedule::session_diff::layers(super::sessions::records(workspace));
    let mut lessons = Vec::new();
    for (course, user) in layers {
        for (target, d) in &user.changes {
            let exam_day = d
                .exam
                .as_ref()
                .and_then(|e| e.mine.as_ref())
                .and_then(|e| e.date);
            let moved = d.when.as_ref().map(|when| when.mine.date);
            lessons.push(RecordedLesson {
                course: course.clone(),
                from: target.slot.date,
                shown: exam_day.or(moved).unwrap_or(target.slot.date),
                room: d
                    .room
                    .as_ref()
                    .is_some_and(|room| room.mine.as_ref().is_some_and(|room| !room.is_empty())),
            });
        }
    }
    lessons
}
