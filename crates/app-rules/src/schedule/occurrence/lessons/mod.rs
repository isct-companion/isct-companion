//! A course's class sessions and published exams through the layered resolver
//! (`schedule::session_diff`, slotledger `kgtded`, `ftq4h5`): the school's
//! sources and the exam timetable are the published layer, the person's
//! session records are their layer, and the resolver keeps one session per
//! course and time slot.
//!
//! A course is read over every date the person's changes join to the date
//! asked for (`reach`): a lesson moved to another day is decided once, on the
//! same input, whichever of the two days is read. Every reader and every
//! write finds a lesson through the same reading: the key a block is drawn
//! under names the lesson as the person's layer names it (`CourseLessons`).
mod converted;
mod legacy;
mod recorded;
mod review;
mod write;

pub use converted::{conversion_time, stamps, LegacyRows, StoredHistory, StoredRow};
pub use legacy::{convert_legacy_sessions, SessionConversion};
pub(crate) use recorded::recorded_lessons;
pub use review::{review_write, session_reviews};
pub(crate) use write::resolved_session;
pub use write::{
    class_days_write, own_room, person_layer, session_undo, session_write, RecordWrites,
    SessionChange, SessionWrite,
};

use super::contracts::{Occurrence, OccurrenceKind, SessionMark};
use super::sessions::{key_date, weekly_session, CourseSessions};
use crate::error::RuleError;
use crate::schedule::session_diff::{
    Availability, Base, Conflict, Delta, Exam, Feed, Input, Issue, Lesson, Published, Slot, Source,
    Target, Time, UserEdits,
};
use crate::workspace::dates::parse_civil_date;
use crate::workspace::periods::{canonical_clock, TeachingPeriod};
use chrono::{NaiveDate, NaiveTime};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

/// What one course brings to a date: the published rows, the blocks they
/// are drawn from, and the class dates the old format added.
#[derive(Clone, Default)]
pub(crate) struct CourseDay {
    pub feeds: Vec<Feed>,
    /// Each published block and its slot; two sources can give one slot.
    pub drawn: Vec<(Slot, Occurrence)>,
    /// The old format's added class dates (`extraClasses`), read only to
    /// convert them.
    pub added: Vec<(Slot, Occurrence)>,
}

/// What every course brings to one date.
pub(crate) type Courses = BTreeMap<String, CourseDay>;

/// One date's resolved sessions, and the keys of those the person
/// cancelled.
#[derive(Default)]
pub(crate) struct Resolved {
    pub blocks: Vec<Occurrence>,
    pub cancelled_by_person: BTreeSet<String>,
}

/// One course's lessons over the dates a read reaches, with the person's
/// layer over them.
pub(crate) struct CourseLessons {
    pub base: Base,
    /// The person's layer the lessons were read with.
    pub user: UserEdits,
    /// Every lesson as drawn, on whichever date it shows.
    pub blocks: Vec<Occurrence>,
    /// Each block before the person's changes, by key.
    pub templates: BTreeMap<String, Occurrence>,
    /// The lesson each key names, as the person's layer names it.
    pub refs: BTreeMap<String, Target>,
    /// What waits for the person, as the resolver found it.
    pub conflicts: Vec<Conflict>,
}

impl CourseSessions<'_> {
    /// The term's class sessions and published exams on `date`, one per
    /// course and time slot.
    pub(super) fn resolved_on(&self, date: &str) -> Result<Rc<Resolved>, RuleError> {
        if let Some(resolved) = self.resolved.borrow().get(date) {
            return Ok(resolved.clone());
        }
        let day = parse_civil_date(date)?;
        let mut resolved = Resolved::default();
        for course in self.courses_reaching(day)? {
            let dates = self.reach(&course, None, day);
            let lessons = self.course_lessons(&course, &dates, None)?;
            for block in lessons.blocks {
                if block.date != date {
                    continue;
                }
                let by_person = lessons.refs.get(&block.key).is_some_and(|at| {
                    lessons
                        .user
                        .changes
                        .get(at)
                        .and_then(|d| d.mark.as_ref())
                        .is_some_and(|mark| mark.mine == SessionMark::Cancelled)
                });
                if by_person {
                    resolved.cancelled_by_person.insert(block.key.clone());
                }
                resolved.blocks.push(block);
            }
        }
        let resolved = Rc::new(resolved);
        self.resolved
            .borrow_mut()
            .insert(date.to_owned(), resolved.clone());
        Ok(resolved)
    }

    /// The courses with a lesson that may show on `day`: those published on
    /// a date the person's changes join to it, and those with a change there.
    fn courses_reaching(&self, day: NaiveDate) -> Result<BTreeSet<String>, RuleError> {
        let mut links = self.legacy_links();
        for user in self.layers.values() {
            links.extend(user.changes.iter().map(|(target, d)| ends(target, d)));
        }
        let dates = joined(&links, BTreeSet::from([day]));
        let mut courses = BTreeSet::new();
        for date in &dates {
            courses.extend(self.day_feeds(&date.to_string())?.keys().cloned());
        }
        // A session only an old change draws, on a day teaching another
        // weekday's timetable (`legacy_running`).
        let running = self.changes.keys().filter(|key| {
            key_date(key)
                .and_then(|date| parse_civil_date(date).ok())
                .is_some_and(|date| dates.contains(&date))
        });
        courses.extend(running.filter_map(|key| self.legacy_running(key)?.course_id));
        for (course, user) in &self.layers {
            let touches = user
                .changes
                .iter()
                .any(|(target, d)| ends(target, d).iter().any(|date| dates.contains(date)));
            if touches {
                courses.insert(course.clone());
            }
        }
        Ok(courses)
    }

    /// The dates a read of `course` on `day` needs whole: `day`, and every
    /// date the person's changes join to it, so a lesson moved to another
    /// day is read with both days' lessons.
    pub(super) fn reach(
        &self,
        course: &str,
        layer: Option<&UserEdits>,
        day: NaiveDate,
    ) -> BTreeSet<NaiveDate> {
        let mut links = self.legacy_links();
        if let Some(user) = layer.or_else(|| self.layers.get(course)) {
            links.extend(user.changes.iter().map(|(target, d)| ends(target, d)));
        }
        joined(&links, BTreeSet::from([day]))
    }

    /// Every date of the term and those the course's changes join to it:
    /// what a write and a review read, so the lessons either side of a
    /// change, and those it may belong to once its own is gone, are found on
    /// any day of the term. A day's agenda reads `reach` alone.
    pub(super) fn term_reach(
        &self,
        course: &str,
        layer: Option<&UserEdits>,
    ) -> BTreeSet<NaiveDate> {
        let mut dates = BTreeSet::new();
        if let Some(range) = &self.range {
            if let (Ok(from), Ok(to)) = (parse_civil_date(&range.from), parse_civil_date(&range.to))
            {
                dates.extend(from.iter_days().take_while(|day| *day <= to));
            }
        }
        let mut links = self.legacy_links();
        if let Some(user) = layer.or_else(|| self.layers.get(course)) {
            links.extend(user.changes.iter().map(|(target, d)| ends(target, d)));
        }
        joined(&links, dates)
    }

    /// The dates each of the old format's changes joins: its session's own,
    /// and those it moves the session or its exam to. Its course is not
    /// read from its key; joining a date too many costs only a read.
    fn legacy_links(&self) -> Vec<Vec<NaiveDate>> {
        self.changes
            .iter()
            .map(|(key, change)| {
                let exam = change.exam.as_ref().and_then(|exam| exam.date.as_deref());
                [key_date(key), change.session_date(), exam]
                    .into_iter()
                    .flatten()
                    .filter_map(|date| parse_civil_date(date).ok())
                    .collect()
            })
            .collect()
    }

    /// What each course publishes on `date`, read once.
    pub(super) fn day_feeds(&self, date: &str) -> Result<Rc<Courses>, RuleError> {
        if let Some(day) = self.days.borrow().get(date) {
            return Ok(day.clone());
        }
        let mut courses = Courses::new();
        self.published_on(date, &mut courses)?;
        let day = Rc::new(courses);
        self.days.borrow_mut().insert(date.to_owned(), day.clone());
        Ok(day)
    }

    /// The published rows and blocks of every course on `date`: the course
    /// sources, and the exam timetable's rows of the term.
    fn published_on(&self, date: &str, courses: &mut Courses) -> Result<(), RuleError> {
        let exams: Vec<(Slot, Occurrence, &crate::schedule::exams::ExamView)> = self
            .published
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

    /// What `course` publishes over `dates`.
    pub(super) fn course_day(
        &self,
        course: &str,
        dates: &BTreeSet<NaiveDate>,
    ) -> Result<CourseDay, RuleError> {
        let mut day = CourseDay::default();
        for date in dates {
            if let Some(found) = self.day_feeds(&date.to_string())?.get(course) {
                day.feeds.extend(found.feeds.iter().cloned());
                day.drawn.extend(found.drawn.iter().cloned());
                day.added.extend(found.added.iter().cloned());
            }
        }
        Ok(day)
    }

    /// The course's lessons over `dates` with the person's layer `layer`
    /// (theirs as stored when none) over them. The records of lessons on
    /// other dates are left out: `reach` joins every date they touch. A
    /// published lesson is drawn from its block, the exam timetable's row
    /// over a weekly session; one the person added, as the course on that
    /// day.
    pub(super) fn course_lessons(
        &self,
        course: &str,
        dates: &BTreeSet<NaiveDate>,
        layer: Option<&UserEdits>,
    ) -> Result<CourseLessons, RuleError> {
        let day = self.course_day(course, dates)?;
        let none = UserEdits::empty(course);
        let stored = layer.or_else(|| self.layers.get(course)).unwrap_or(&none);
        let records = stored.within(|target| dates.contains(&target.slot.date));
        let user = self.with_legacy(course, &day, dates, records)?;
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
        let agenda = base.resolve(&user)?;
        // The lesson a change names, as blocks and flags both find it: one
        // the person added by its own slot, a published one by the lesson
        // its slot names (a lesson they chose is the record's own target).
        let canonical = |target: Target| {
            if target.added {
                target
            } else {
                Target {
                    slot: base.canonical(target.slot),
                    added: false,
                }
            }
        };
        // A lesson whose published facts changed under the person's own, or
        // whose move waits for them, keeps their values until they choose.
        let waiting: BTreeSet<Target> = agenda
            .conflicts
            .iter()
            .filter(|conflict| {
                matches!(
                    conflict.issue,
                    Issue::Fields(_) | Issue::Unsettled(_) | Issue::Occupied
                )
            })
            .map(|conflict| canonical(conflict.reference.target()))
            .collect();
        let mut lessons = CourseLessons {
            base: base.clone(),
            user: user.clone(),
            blocks: Vec::new(),
            templates: BTreeMap::new(),
            refs: BTreeMap::new(),
            conflicts: agenda.conflicts.clone(),
        };
        for session in &agenda.sessions {
            let named = session.reference.target();
            let at = canonical(named);
            let template = match drawn.get(&at) {
                Some((_, block)) => block.clone(),
                None if at.added => match self.added_block(course, at) {
                    Some(block) => block,
                    None => continue,
                },
                None => continue,
            };
            let mut block = template.clone();
            draw(&mut block, &session.shown, &self.periods)?;
            if user.changes.contains_key(&named) {
                block.overridden = Some(true);
            }
            if waiting.contains(&at) {
                block.source_changed = Some(true);
            }
            lessons.refs.insert(block.key.clone(), named);
            lessons.templates.insert(block.key.clone(), template);
            lessons.blocks.push(block);
        }
        Ok(lessons)
    }

    /// The block a lesson the person added is drawn from: the course on its
    /// day, under `<course>-extra-<start>-<end>-<date>`, its slot's times.
    fn added_block(&self, course: &str, at: Target) -> Option<Occurrence> {
        let course = self.courses.iter().find(|row| row.meta.id == course)?;
        let (date, start, end) = at.slot.span(&self.periods).ok()?;
        let key = format!(
            "{}-extra-{}-{}-{date}",
            course.meta.id,
            start.format("%H%M"),
            end.format("%H%M")
        );
        Some(super::courses::course_occurrence(
            course,
            key,
            &date.to_string(),
            crate::rooms::RoomText::typed(""),
            (String::new(), String::new()),
        ))
    }

    /// The course, its lessons and the lesson the session `key` names, read
    /// as the agenda reads it, over the person's layer `layer` (theirs as
    /// stored when none).
    pub(super) fn locate(
        &self,
        key: &str,
        layer: Option<&UserEdits>,
    ) -> Result<Option<(String, CourseLessons, Target)>, RuleError> {
        let Some(date) = key_date(key) else {
            return Ok(None);
        };
        let day = parse_civil_date(date)?;
        let mut courses = self.courses_reaching(day)?;
        courses.extend(layer.map(|user| user.course().to_owned()));
        for course in courses {
            let layer = layer.filter(|user| user.course() == course);
            let dates = self.reach(&course, layer, day);
            let lessons = self.course_lessons(&course, &dates, layer)?;
            if let Some(&at) = lessons.refs.get(key) {
                return Ok(Some((course, lessons, at)));
            }
        }
        Ok(None)
    }
}

/// The dates a change to the lesson `target` touches: the lesson's own, and
/// those it moves the lesson or its exam to.
fn ends(target: &Target, d: &Delta) -> Vec<NaiveDate> {
    let mut dates = vec![target.slot.date];
    dates.extend(d.when.as_ref().map(|when| when.mine.date));
    dates.extend(
        d.exam
            .as_ref()
            .and_then(|exam| exam.mine.as_ref())
            .and_then(|exam| exam.date),
    );
    dates
}

/// `dates` and every date a link joins to them, transitively.
fn joined(links: &[Vec<NaiveDate>], mut dates: BTreeSet<NaiveDate>) -> BTreeSet<NaiveDate> {
    loop {
        let before = dates.len();
        for link in links {
            if link.iter().any(|date| dates.contains(date)) {
                dates.extend(link.iter().copied());
            }
        }
        if dates.len() == before {
            return dates;
        }
    }
}

pub(super) fn clock_time(start: Option<&str>, end: Option<&str>) -> Option<Time> {
    let parse = |raw: &str| NaiveTime::parse_from_str(&canonical_clock(raw)?, "%H:%M").ok();
    Some(Time::Clock {
        start: parse(start?)?,
        end: parse(end?)?,
    })
}

/// The slot an agenda block holds.
pub(super) fn block_slot(block: &Occurrence) -> Option<Slot> {
    Some(Slot {
        date: parse_civil_date(&block.date).ok()?,
        time: clock_time(Some(&block.start_time), Some(&block.end_time))?,
    })
}

/// Whether two slots share time, each read through the teaching clock.
pub(super) fn spans_meet(a: Slot, b: Slot, periods: &[TeachingPeriod]) -> bool {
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
    periods: &[TeachingPeriod],
) -> Result<(), RuleError> {
    let (date, start, end) = shown.when.span(periods)?;
    block.date = date.to_string();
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
