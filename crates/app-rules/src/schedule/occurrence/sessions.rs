//! The class sessions of a term: those its courses have on a date by the
//! weekly timetable, by the class dates the person added and by an intensive
//! course's days, each as the person changed it. A session keeps the key it
//! is made under here wherever it moves. A weekly session's key names its
//! course, its time and its date, so a form opened on it still names that
//! lesson after the course's meetings are reordered; the old format's
//! changes name it by the meeting's position (`legacy_key`).
use super::change::changed;
use super::contracts::Occurrence;
use super::courses::{course_occurrence, meeting_occurrence, scheduled_courses};
use super::times::meeting_clock;
use crate::error::RuleError;
use crate::rooms::{RoomText, Rooms};
use crate::schedule::alternation::{self, Alternation, Resolution};
use crate::schedule::calendar::{calendar_state, quarter_range, QuarterRange};
use crate::schedule::class_room;
use crate::schedule::course_scope::{enrolments, placement_terms, plan_states, PlanState};
use crate::schedule::exams::ExamView;
use crate::schedule::school_reads::SchoolReads;
use crate::schedule::session_diff::{self, UserEdits};
use crate::workspace::contracts::{
    Course, IntensiveSchedule, Meeting, ScheduleChange, ScheduleOverride,
};
use crate::workspace::dates::{parse_civil_date, weekday};
use crate::workspace::periods::{clock_for_periods, teaching_periods, TeachingPeriod};
use crate::workspace::records::text;
use crate::workspace::rows;
use serde_json::Value;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

/// The course sources and single-session changes used by every dated read of a term.
pub(crate) struct CourseSessions<'a> {
    pub(super) workspace: &'a Value,
    pub(super) rooms: &'a Rooms,
    pub(crate) term: String,
    pub(super) courses: Vec<Course>,
    pub(crate) range: Option<QuarterRange>,
    pub(super) periods: Vec<TeachingPeriod>,
    /// By session key, in order: sessions moved to one day keep that order.
    pub(super) changes: BTreeMap<String, ScheduleChange>,
    /// When each stored change was last saved, by its target key.
    pub(super) changed_at: HashMap<String, String>,
    /// The person's layer of each course: their session records
    /// (slotledger `ftq4h5`). The changes above are the old format's, read
    /// only to convert them.
    pub(super) layers: BTreeMap<String, UserEdits>,
    intensive: Vec<IntensiveSchedule>,
    pub(super) enrolled: HashSet<String>,
    /// The term's drafts, each in its state (`plan_states`).
    pub(super) states: HashMap<String, PlanState>,
    /// The term's rows of the exam timetable, with the person's corrections
    /// (`published_exam_views`): a lesson moved to another day meets that
    /// day's exams too.
    pub(super) published: Vec<ExamView>,
    /// What each course publishes on a date, read once per date.
    pub(super) days: RefCell<BTreeMap<String, Rc<super::lessons::Courses>>>,
    /// Each date's resolved sessions, resolved once per date.
    pub(super) resolved: RefCell<BTreeMap<String, Rc<super::lessons::Resolved>>>,
}

/// What the calendar makes of a date in the quarter, for every course alike.
struct Day<'a> {
    date: &'a str,
    weekday: u8,
    /// The weekday whose timetable is taught: another one's on a replacement
    /// day.
    teaching_weekday: u8,
    /// A closed day, or one outside the teaching weeks.
    weekly_classes_stop: bool,
}

impl<'a> CourseSessions<'a> {
    pub(crate) fn new(
        workspace: &'a Value,
        rooms: &'a Rooms,
        term: &str,
    ) -> Result<Self, RuleError> {
        let changes: BTreeMap<_, _> = rows::all::<ScheduleChange>(workspace)
            .filter(ScheduleChange::names_session)
            .map(|change| (change.target_key.clone(), change))
            .collect();
        let layers = session_diff::layers(records(workspace));
        Ok(Self {
            workspace,
            rooms,
            term: term.into(),
            courses: scheduled_courses(workspace, term),
            range: quarter_range(workspace, term)?,
            periods: teaching_periods(workspace)?,
            changes,
            changed_at: rows::all::<ScheduleOverride>(workspace)
                .map(|row| (row.change.target_key, row.meta.updated_at))
                .collect(),
            layers,
            intensive: rows::all(workspace).collect(),
            enrolled: enrolments(workspace)
                .filter(|row| row.term_id == term)
                .map(|row| row.course_id)
                .collect(),
            states: plan_states(workspace, term)
                .into_iter()
                .map(|(id, state)| (id.to_owned(), state))
                .collect(),
            published: Vec::new(),
            days: RefCell::default(),
            resolved: RefCell::default(),
        })
    }

    /// The term's sessions with its rows of the exam timetable, as every
    /// agenda reads them.
    pub(crate) fn for_term(
        workspace: &'a Value,
        school: &'a SchoolReads,
        term: &str,
    ) -> Result<Self, RuleError> {
        let mut sessions = Self::new(workspace, &school.rooms, term)?;
        sessions.published = crate::schedule::exams::published_exam_views(workspace, school, term);
        Ok(sessions)
    }

    /// Whether `key` names a row of the exam timetable this term draws.
    pub(crate) fn is_published_exam(&self, key: &str) -> bool {
        self.published.iter().any(|exam| exam.key == key)
    }

    /// The session a stored key names, at its original date.
    pub(crate) fn original(&self, key: &str) -> Result<Option<Occurrence>, RuleError> {
        let Some(date) = key_date(key) else {
            return Ok(None);
        };
        Ok(self.sources(date, Some(key))?.pop())
    }

    /// `session` with the person's `change` to it; none when that hides it.
    pub(crate) fn edited(
        &self,
        session: Occurrence,
        change: &ScheduleChange,
    ) -> Option<Occurrence> {
        changed(session, change, &self.periods)
    }

    /// The sessions the courses have on `date` before any change of the
    /// person's, course by course; with `only`, the one under that key.
    pub(super) fn sources(
        &self,
        date: &str,
        only: Option<&str>,
    ) -> Result<Vec<Occurrence>, RuleError> {
        let Some(day) = self.day(date)? else {
            return Ok(Vec::new());
        };
        let mut blocks = Vec::new();
        for course in &self.courses {
            blocks.extend(self.weekly_sessions(course, &day, only));
            let added = self.added_session(course, &day, only, &blocks);
            blocks.extend(added);
            blocks.extend(self.intensive_sessions(course, &day, only));
        }
        Ok(blocks)
    }

    fn day<'d>(&self, date: &'d str) -> Result<Option<Day<'d>>, RuleError> {
        let weekday = weekday(date)?;
        let Some(range) = self.range.as_ref().filter(|range| range.contains(date)) else {
            return Ok(None);
        };
        let state = calendar_state(self.workspace, date);
        let kind = state.as_ref().and_then(|row| text(row, "type"));
        let replacement = kind == Some("replacement");
        let closed = matches!(kind, Some("holiday" | "no-class" | "break"));
        Ok(Some(Day {
            date,
            weekday,
            teaching_weekday: state
                .as_ref()
                .filter(|_| replacement)
                .and_then(replacement_weekday)
                .unwrap_or(weekday),
            weekly_classes_stop: closed || !replacement && range.outside_teaching(date),
        }))
    }

    /// The course's weekly meetings the day's timetable has, in order: what
    /// both a day's blocks and a key's lookup read, so the two never pick
    /// different meetings.
    fn weekly_on<'s>(
        &'s self,
        course: &'s Course,
        day: &'s Day<'s>,
    ) -> impl Iterator<Item = WeeklyTurn<'s>> + 's {
        let course_id = &course.meta.id;
        let turns = alternation::resolve(self.workspace, course, &self.term, day.date, true);
        let meetings = course.meetings.iter().enumerate();
        meetings.filter_map(move |(index, meeting)| {
            if meeting
                .valid_from
                .as_deref()
                .is_some_and(|from| day.date < from)
                || meeting.valid_to.as_deref().is_some_and(|to| day.date > to)
            {
                return None;
            }
            let key = weekly_key(course_id, meeting, day.date, &self.periods)?;
            let (alternation, cancelled) = self.weekly_turn(meeting, day, &turns)?;
            Some(WeeklyTurn {
                index,
                meeting,
                key,
                alternation,
                cancelled,
            })
        })
    }

    /// The course's weekly sessions the day's timetable has; with `only`,
    /// the one under that key or the old format's key for it.
    fn weekly_sessions<'s>(
        &'s self,
        course: &'s Course,
        day: &'s Day<'s>,
        only: Option<&'s str>,
    ) -> impl Iterator<Item = Occurrence> + 's {
        let course_id = &course.meta.id;
        self.weekly_on(course, day).filter_map(move |turn| {
            let legacy = format!("{course_id}-weekly-{}-{}", turn.index, day.date);
            if !(asked_for(only, &turn.key) || asked_for(only, &legacy)) {
                return None;
            }
            let meeting = turn.meeting;
            let mut block =
                meeting_occurrence(course, meeting, turn.key, day.date, self.rooms, &self.periods)?;
            block.alternation = turn.alternation;
            block.cancelled = turn.cancelled.then_some(true);
            block.source_changed = class_room::conflict(course, meeting, self.rooms)
                .is_some()
                .then_some(true);
            Some(block)
        })
    }

    /// Whether the day's timetable has this weekly meeting: the mark of its
    /// alternating course, and whether it stands cancelled.
    fn weekly_turn(
        &self,
        meeting: &Meeting,
        day: &Day<'_>,
        turns: &Resolution,
    ) -> Option<(Option<Alternation>, bool)> {
        match turns {
            Resolution::Show { alternation, cancelled } => meeting
                .days
                .contains(&day.weekday)
                .then(|| (Some(alternation.clone()), *cancelled)),
            // Exam weeks and closed days keep the weekly session as
            // cancelled, so the person can mark it as running. A day that
            // teaches another weekday's timetable has none of its own: an
            // old change marking one as running is a lesson the person
            // added (`legacy_running`).
            Resolution::Weekly(marker) => meeting
                .days
                .contains(&day.teaching_weekday)
                .then(|| (marker.clone(), day.weekly_classes_stop)),
            Resolution::Hide => None,
        }
    }

    /// The weekly session an old change marks as running on a day whose
    /// timetable does not have it (one teaching another weekday's): the
    /// meeting at its usual time and room, which the conversion makes a
    /// lesson of the person's own. The old format drew it from the mark
    /// alone, so the published layer must not.
    pub(super) fn legacy_running(&self, key: &str) -> Option<Occurrence> {
        let change = self.changes.get(key)?;
        if change.mark.as_deref() != Some("class") {
            return None;
        }
        let (course, _, meeting) = self.weekly_meeting(key)?;
        let date = key_date(key)?;
        let day = self.day(date).ok().flatten()?;
        if !meeting.days.contains(&day.weekday) || meeting.days.contains(&day.teaching_weekday) {
            return None;
        }
        meeting_occurrence(course, meeting, key.to_owned(), date, self.rooms, &self.periods)
    }

    /// A class date the person added (slotledger `3eb157`): the course meets
    /// at its usual time for that weekday, unless one of the sessions
    /// `so_far` on the day already has it meet and stays on the day.
    fn added_session(
        &self,
        course: &Course,
        day: &Day<'_>,
        only: Option<&str>,
        so_far: &[Occurrence],
    ) -> Option<Occurrence> {
        if !course.extra_classes().iter().any(|date| date == day.date) {
            return None;
        }
        let course_id = &course.meta.id;
        let key = format!("{course_id}-extra-{}", day.date);
        let meets = so_far.iter().any(|block| {
            block.course_id.as_ref() == Some(course_id)
                && block.cancelled != Some(true)
                && !self.moved_away(block)
        });
        if meets || !asked_for(only, &key) {
            return None;
        }
        let usual = course
            .meetings
            .iter()
            .find(|meeting| meeting.days.contains(&day.weekday))
            .or_else(|| course.meetings.first())?;
        meeting_occurrence(course, usual, key, day.date, self.rooms, &self.periods)
    }

    fn moved_away(&self, session: &Occurrence) -> bool {
        let key = self.legacy_key(&session.key);
        self.changes
            .get(key.as_deref().unwrap_or(&session.key))
            .and_then(|change| self.edited(session.clone(), change))
            .is_some_and(|changed| changed.date != session.date)
    }

    /// The days set for an intensive course, whatever the calendar says. A day
    /// whose periods cannot be read is left out; `schedule_problems` reports it.
    fn intensive_sessions<'s>(
        &'s self,
        course: &'s Course,
        day: &'s Day<'s>,
        only: Option<&'s str>,
    ) -> impl Iterator<Item = Occurrence> + 's {
        let schedules = self.intensive_schedules(&course.meta.id);
        schedules.filter_map(move |row| {
            if day.date < row.from.as_str() || day.date > row.to.as_str() {
                return None;
            }
            let key = format!("{}-{}", row.meta.id, day.date);
            if !asked_for(only, &key) {
                return None;
            }
            let mut days = row.days.iter().flatten();
            let (first, last) = days.find(|set| set.date == day.date)?.periods?;
            let (start, end) = clock_for_periods(&self.periods, [first, last]).ok()?;
            let room = RoomText::typed(row.room.as_deref().unwrap_or_default());
            let clock = (start.into(), end.into());
            Some(course_occurrence(course, key, day.date, room, clock))
        })
    }

    pub(super) fn intensive_schedules<'s>(
        &'s self,
        course_id: &'s str,
    ) -> impl Iterator<Item = &'s IntensiveSchedule> + 's {
        self.intensive
            .iter()
            .filter(move |row| row.course_id == course_id)
    }

    /// The course, the position and the meeting a weekly session's key
    /// names: by its time, or by the position the old format's keys give.
    pub(super) fn weekly_meeting(&self, key: &str) -> Option<(&Course, usize, &Meeting)> {
        let date = key_date(key)?;
        let named = key.strip_suffix(date)?.strip_suffix('-')?;
        self.courses.iter().find_map(|course| {
            let rest = named
                .strip_prefix(course.meta.id.as_str())?
                .strip_prefix("-weekly-")?;
            if let Ok(index) = rest.parse::<usize>() {
                return Some((course, index, course.meetings.get(index)?));
            }
            // The meeting the day's timetable has under that key: meetings
            // at one time on two weekdays, or one that ends as another
            // starts, share the time.
            let day = self.day(date).ok().flatten()?;
            let index = self
                .weekly_on(course, &day)
                .find(|turn| turn.key == key)?
                .index;
            Some((course, index, course.meetings.get(index)?))
        })
    }

    /// The key the old format's changes give the weekly session `key` names;
    /// none for another session.
    pub(super) fn legacy_key(&self, key: &str) -> Option<String> {
        let (course, index, _) = self.weekly_meeting(key)?;
        Some(format!("{}-weekly-{index}-{}", course.meta.id, key_date(key)?))
    }
}

/// A weekly meeting on one day: its position among the course's meetings,
/// its key, its alternation mark and whether it stands cancelled.
struct WeeklyTurn<'s> {
    index: usize,
    meeting: &'s Meeting,
    key: String,
    alternation: Option<Alternation>,
    cancelled: bool,
}

/// The key of `course`'s weekly `meeting` on `date`: its course, its clock
/// times and its date. None when the meeting's times cannot be read.
fn weekly_key(
    course: &str,
    meeting: &Meeting,
    date: &str,
    periods: &[TeachingPeriod],
) -> Option<String> {
    let (start, end) = meeting_clock(meeting, periods).ok()?;
    Some(format!(
        "{course}-weekly-{}-{}-{date}",
        start.replace(':', ""),
        end.replace(':', "")
    ))
}

fn asked_for(only: Option<&str>, key: &str) -> bool {
    only.is_none_or(|only| only == key)
}

fn replacement_weekday(row: &Value) -> Option<u8> {
    u8::try_from(row.get("replacementDay")?.as_u64()?).ok()
}

/// The class session a stored key names: as the published sources and the
/// course have it, or with the person's `change` to it applied. None when no
/// class has that key, or the change hides it.
pub fn session_with(
    workspace: &Value,
    rooms: &Rooms,
    key: &str,
    change: Option<&ScheduleChange>,
) -> Result<Option<Occurrence>, RuleError> {
    Ok(
        session_source(workspace, rooms, key)?.and_then(|(sessions, session)| match change {
            Some(change) => sessions.edited(session, change),
            None => Some(session),
        }),
    )
}

/// The course and the meeting behind the weekly class session `key` names, the
/// course as its quarter's timetable has it.
pub(crate) fn weekly_meeting(
    workspace: &Value,
    rooms: &Rooms,
    key: &str,
) -> Result<Option<(Course, Meeting)>, RuleError> {
    Ok(session_source(workspace, rooms, key)?.and_then(|(sessions, _)| {
        let (course, _, meeting) = sessions.weekly_meeting(key)?;
        Some((course.clone(), meeting.clone()))
    }))
}

/// The quarter whose timetable has the class session `key` names, and that
/// session as published.
fn session_source<'a>(
    workspace: &'a Value,
    rooms: &'a Rooms,
    key: &str,
) -> Result<Option<(CourseSessions<'a>, Occurrence)>, RuleError> {
    for term in placement_terms(workspace) {
        let sessions = CourseSessions::new(workspace, rooms, &term)?;
        if let Some(session) = sessions.original(key)? {
            return Ok(Some((sessions, session)));
        }
    }
    Ok(None)
}

/// The civil date a class session key ends with.
pub fn key_date(key: &str) -> Option<&str> {
    key.get(key.len().saturating_sub(10)..)
        .filter(|date| parse_civil_date(date).is_ok())
}

/// Whether `key` names a session of a course's weekly meetings; an added
/// class and an intensive day are dated on their own.
pub(super) fn weekly_session(key: &str) -> bool {
    key.contains("-weekly-")
}

/// The person's session records the workspace holds, deleted ones left out.
pub(super) fn records(workspace: &Value) -> impl Iterator<Item = &Value> {
    workspace["sessionRecords"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|row| row.get("deletedAt").is_none_or(Value::is_null))
}
