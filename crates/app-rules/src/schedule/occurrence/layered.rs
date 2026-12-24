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

/// What one course brings to the dates read: published rows, the blocks they
/// are drawn from, and the person's records.
#[derive(Default)]
struct CourseDay {
    feeds: Vec<Feed>,
    /// The block each published slot is drawn from, by that slot.
    drawn: BTreeMap<Slot, Occurrence>,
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
        // A session moved here is read at its own date, with the rest of
        // that day's sessions, so its course's layers are whole.
        let mut dates = BTreeSet::from([date.to_string()]);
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
        let mut resolved = Vec::new();
        for (course, day) in courses {
            resolved.extend(self.resolve_course(&course, day, &dates, date)?);
        }
        Ok(resolved)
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
            // One source keeps one row a slot: a second meeting of the course
            // over the same time is the same session (as `one_per_slot` drew
            // it before), not a second one.
            if day.drawn.keys().any(|other| same_time(*other, slot)) {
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
            day.drawn.insert(slot, block);
        }
        for (slot, block, exam) in exams {
            let Some(course) = block.course_id.clone() else {
                continue;
            };
            let day = courses.entry(course).or_default();
            let taken = day.feeds.iter().any(|feed| {
                feed.source == Source::Subscription
                    && feed.facts.is_some()
                    && same_time(feed.slot, slot)
            });
            if taken {
                continue;
            }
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
            day.drawn.insert(slot, block);
        }
        Ok(())
    }

    fn resolve_course(
        &self,
        course: &str,
        day: CourseDay,
        dates: &BTreeSet<String>,
        date: &str,
    ) -> Result<Vec<Occurrence>, RuleError> {
        let base = Base::fold(course, &self.periods, Availability::Complete, day.feeds)?;
        let published = |slot: Slot| Target {
            slot: base.canonical(slot),
            added: false,
        };
        // The person's stored changes name the session they were made on, by
        // its key; the block under each key says which lesson that is. A
        // slot several blocks share is drawn from the one the person
        // changed, else from the exam timetable's row, so its key is the one
        // an edit of the slot writes to.
        let mut targets = BTreeMap::<String, Target>::new();
        let mut by_block = BTreeMap::<String, Occurrence>::new();
        let mut ranked = BTreeMap::<Target, ((bool, bool), Occurrence)>::new();
        for (slot, block) in day.drawn {
            let at = published(slot);
            targets.insert(block.key.clone(), at);
            by_block.insert(block.key.clone(), block.clone());
            let rank = (
                self.changes.contains_key(&block.key),
                !block.key.contains("-weekly-"),
            );
            if ranked.get(&at).is_none_or(|(held, _)| rank > *held) {
                ranked.insert(at, (rank, block));
            }
        }
        let mut drawn: BTreeMap<Target, Occurrence> = ranked
            .into_iter()
            .map(|(at, (_, block))| (at, block))
            .collect();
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
            by_block.insert(block.key.clone(), block.clone());
            // The published lesson there, as the person's changes leave it:
            // cancelled where it stood, or not there at all.
            let stays_cancelled = base.standing(at.slot, &moved).is_some_and(|(shown, held)| {
                !held && spans_meet(shown.when, at.slot, &self.periods)
            });
            match stays_cancelled {
                // An added date on a day the calendar cancelled the class
                // marks that session as running; it is drawn as the added
                // date unless the person changed the cancelled session itself.
                true => {
                    targets.insert(block.key.clone(), at);
                    let changed = drawn
                        .get(&at)
                        .is_some_and(|held| self.changes.contains_key(&held.key));
                    if !changed {
                        drawn.insert(at, block.clone());
                    }
                    user = edit(&base, &user, at, mark_draft(SessionMark::Class)).unwrap_or(user);
                }
                // A free slot, or one the person moved the session away from:
                // a lesson of their own.
                false => match base.extra(&moved, slot) {
                    Ok(form) => {
                        let own = Target { slot, added: true };
                        targets.insert(block.key.clone(), own);
                        drawn.insert(own, block.clone());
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
                },
            }
        }
        let mut by_key = BTreeMap::<Target, String>::new();
        for (key, change) in saved {
            let Some(&at) = targets.get(key) else {
                continue;
            };
            if let Some(next) = apply_change(&base, &user, at, change) {
                user = next;
                by_key.insert(at, key.clone());
            }
        }
        let agenda = base.resolve(&user)?;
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
                published(reference.original)
            };
            // Drawn under the key of the change that decided the lesson last.
            let decided = by_key.get(&at).and_then(|key| by_block.get(key));
            let Some(template) = decided.or_else(|| drawn.get(&at)) else {
                continue;
            };
            let by_person = by_key.contains_key(&at) || user.changes.contains_key(&at);
            let mut block = template.clone();
            draw(&mut block, shown, &self.periods)?;
            if by_person {
                block.overridden = Some(true);
            }
            resolved.push(block);
        }
        Ok(resolved)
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
