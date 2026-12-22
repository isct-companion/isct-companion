//! The class sessions of a term: those its courses have on a date by the
//! weekly timetable, by the class dates the person added and by an intensive
//! course's days, each as the person changed it. A session keeps the key it
//! is made under here wherever it moves, and stored changes name it by that.
use super::change::{changed, names_session, session_date};
use super::contracts::Occurrence;
use super::courses::{course_occurrence, meeting_occurrence, scheduled_courses};
use super::times::period_pair;
use crate::error::RuleError;
use crate::rooms::{RoomText, Rooms};
use crate::schedule::alternation::{self, Alternation, Resolution};
use crate::schedule::calendar::{calendar_state, quarter_range, QuarterRange};
use crate::schedule::class_room;
use crate::schedule::course_scope::placement_terms;
use crate::workspace::contracts::{Course, Meeting};
use crate::workspace::dates::{parse_civil_date, weekday};
use crate::workspace::periods::{clock_for_periods, teaching_periods, TeachingPeriod};
use crate::workspace::records::{array, text, text_or_empty, visible};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// The course sources and single-session changes used by every dated read of a term.
pub(crate) struct CourseSessions<'a> {
    pub(super) workspace: &'a Value,
    pub(super) rooms: &'a Rooms,
    pub(crate) term: &'a str,
    pub(super) courses: Vec<Course>,
    pub(crate) range: Option<QuarterRange>,
    pub(super) periods: Vec<TeachingPeriod>,
    /// By session key, in order: sessions moved to one day keep that order.
    changes: BTreeMap<&'a str, &'a Value>,
    /// The changes that put a session on another day, by that day.
    moved: HashMap<&'a str, Vec<(&'a str, &'a Value)>>,
    pub(super) enrolled: HashSet<&'a str>,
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
        term: &'a str,
    ) -> Result<Self, RuleError> {
        let changes: BTreeMap<_, _> = array(workspace, "scheduleOverrides")
            .iter()
            .filter(|row| visible(row) && names_session(row))
            .filter_map(|row| Some((text(row, "targetKey")?, row)))
            .collect();
        let mut moved: HashMap<_, Vec<_>> = HashMap::new();
        for (&key, &row) in &changes {
            if let Some(date) = session_date(row).filter(|date| Some(*date) != key_date(key)) {
                moved.entry(date).or_default().push((key, row));
            }
        }
        Ok(Self {
            workspace,
            rooms,
            term,
            courses: scheduled_courses(workspace, term),
            range: quarter_range(workspace, term)?,
            periods: teaching_periods(workspace)?,
            changes,
            moved,
            enrolled: array(workspace, "memberships")
                .iter()
                .filter(|row| visible(row) && text(row, "termId") == Some(term))
                .filter_map(|row| text(row, "courseId"))
                .collect(),
        })
    }

    /// The sessions on `date` as the person changed them: the day's own, then
    /// the ones moved here from another day.
    pub(super) fn classes_on(&self, date: &str) -> Result<Vec<Occurrence>, RuleError> {
        let mut blocks: Vec<_> = self
            .sources(date, None)?
            .into_iter()
            .filter_map(|session| match self.changes.get(session.key.as_str()) {
                Some(change) => self.edited(session, change),
                None => Some(session),
            })
            .collect();
        for &(key, change) in self.moved.get(date).into_iter().flatten() {
            if let Some(session) = self.original(key)? {
                blocks.extend(self.edited(session, change));
            }
        }
        blocks.retain(|block| block.date == date);
        Ok(blocks)
    }

    /// The session a stored key names, at its original date.
    pub(crate) fn original(&self, key: &str) -> Result<Option<Occurrence>, RuleError> {
        let Some(date) = key_date(key) else {
            return Ok(None);
        };
        Ok(self.sources(date, Some(key))?.pop())
    }

    /// `session` with the person's `change` to it; none when that hides it.
    pub(crate) fn edited(&self, session: Occurrence, change: &Value) -> Option<Occurrence> {
        changed(session, change, &self.periods)
    }

    /// The sessions the courses have on `date` before any change of the
    /// person's, course by course; with `only`, the one under that key.
    fn sources(&self, date: &str, only: Option<&str>) -> Result<Vec<Occurrence>, RuleError> {
        let Some(day) = self.day(date)? else {
            return Ok(Vec::new());
        };
        let mut blocks = Vec::new();
        for course in &self.courses {
            blocks.extend(self.weekly_sessions(course, &day, only));
            let added = self.added_session(course, &day, only, &blocks);
            blocks.extend(added);
            for session in self.intensive_sessions(course, &day, only) {
                blocks.push(session?);
            }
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

    /// The course's weekly meetings the day's timetable has.
    fn weekly_sessions<'s>(
        &'s self,
        course: &'s Course,
        day: &'s Day<'s>,
        only: Option<&'s str>,
    ) -> impl Iterator<Item = Occurrence> + 's {
        let course_id = &course.meta.id;
        let turns = alternation::resolve(self.workspace, course, self.term, day.date, true);
        let meetings = course.meetings.iter().enumerate();
        meetings.filter_map(move |(index, meeting)| {
            let key = format!("{course_id}-weekly-{index}-{}", day.date);
            if !asked_for(only, &key)
                || meeting
                    .valid_from
                    .as_deref()
                    .is_some_and(|from| day.date < from)
                || meeting.valid_to.as_deref().is_some_and(|to| day.date > to)
            {
                return None;
            }
            let (alternation, cancelled) = self.weekly_turn(meeting, &key, day, &turns)?;
            let mut block =
                meeting_occurrence(course, meeting, key, day.date, self.rooms, &self.periods)?;
            block.alternation = alternation;
            block.cancelled = cancelled.then_some(true);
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
        key: &str,
        day: &Day<'_>,
        turns: &Resolution,
    ) -> Option<(Option<Alternation>, bool)> {
        match turns {
            Resolution::Show {
                alternation,
                cancelled,
            } => meeting
                .days
                .contains(&day.weekday)
                .then(|| (Some(alternation.clone()), *cancelled)),
            // Exam weeks and closed days keep the weekly session as
            // cancelled, so the person can mark it as running.
            Resolution::Weekly(marker) => (meeting.days.contains(&day.teaching_weekday)
                || meeting.days.contains(&day.weekday) && self.marked_as_running(key))
            .then(|| (marker.clone(), day.weekly_classes_stop)),
            Resolution::Hide => None,
        }
    }

    fn marked_as_running(&self, key: &str) -> bool {
        let change = self.changes.get(key);
        change.and_then(|row| text(row, "mark")) == Some("class")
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
        self.changes
            .get(session.key.as_str())
            .and_then(|change| self.edited(session.clone(), change))
            .is_some_and(|changed| changed.date != session.date)
    }

    /// The days set for an intensive course, whatever the calendar says.
    fn intensive_sessions<'s>(
        &'s self,
        course: &'s Course,
        day: &'s Day<'s>,
        only: Option<&'s str>,
    ) -> impl Iterator<Item = Result<Occurrence, RuleError>> + 's {
        let schedules = self.intensive_schedules(&course.meta.id);
        schedules.filter_map(move |row| {
            let within = text(row, "from").is_some_and(|from| day.date >= from)
                && text(row, "to").is_some_and(|to| day.date <= to);
            if !within {
                return None;
            }
            let key = format!("{}-{}", text_or_empty(row, "id"), day.date);
            if !asked_for(only, &key) {
                return None;
            }
            let set = array(row, "days")
                .iter()
                .find(|set| text(set, "date") == Some(day.date))?;
            let periods = period_pair(set).ok()??;
            let room = RoomText::typed(text_or_empty(row, "room"));
            Some(
                clock_for_periods(&self.periods, periods).map(|(start, end)| {
                    let clock = (start.into(), end.into());
                    course_occurrence(course, key, day.date, room, clock)
                }),
            )
        })
    }

    pub(super) fn intensive_schedules<'s>(
        &'s self,
        course_id: &'s str,
    ) -> impl Iterator<Item = &'s Value> + 's {
        array(self.workspace, "intensiveSchedules")
            .iter()
            .filter(move |row| visible(row) && text(row, "courseId") == Some(course_id))
    }

    /// The course and the meeting a weekly session's key names.
    fn weekly_meeting(&self, key: &str) -> Option<(&Course, &Meeting)> {
        let key = key.strip_suffix(key_date(key)?)?.strip_suffix('-')?;
        self.courses.iter().find_map(|course| {
            let index = key
                .strip_prefix(course.meta.id.as_str())?
                .strip_prefix("-weekly-")?;
            let meeting = course.meetings.get(index.parse::<usize>().ok()?)?;
            Some((course, meeting))
        })
    }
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
    change: Option<&Value>,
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
    Ok(
        session_source(workspace, rooms, key)?.and_then(|(sessions, _)| {
            let (course, meeting) = sessions.weekly_meeting(key)?;
            Some((course.clone(), meeting.clone()))
        }),
    )
}

/// The quarter whose timetable has the class session `key` names, and that
/// session as published.
fn session_source<'a>(
    workspace: &'a Value,
    rooms: &'a Rooms,
    key: &str,
) -> Result<Option<(CourseSessions<'a>, Occurrence)>, RuleError> {
    for term in placement_terms(workspace).collect::<BTreeSet<_>>() {
        let sessions = CourseSessions::new(workspace, rooms, term)?;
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
