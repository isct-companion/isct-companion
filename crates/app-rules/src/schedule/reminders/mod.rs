//! Which reminders are due when. Delivering them, and keeping which were, is
//! the reminder services'.
use crate::error::RuleError;
use crate::schedule::course_scope::term_courses;
use crate::schedule::exams::{exam_terms_reaching, published_sessions_by_date};
use crate::schedule::occurrence::{
    key_date, recorded_lessons, AgendaOptions, CourseSessions, Occurrence, OccurrenceKind,
};
use crate::schedule::school_reads::SchoolReads;
use crate::schedule::tasks::{assignment_finished, due_at};
use crate::text::locale::ContentLanguage;
use crate::workspace::changes::WorkspaceChange;
use crate::workspace::contracts::{Assignment, Notifications, Workspace};
use crate::workspace::dates::{parse_civil_date, tokyo_date};
use crate::workspace::rows;
use chrono::{DateTime, Duration, FixedOffset, NaiveDate};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
#[cfg(feature = "ts")]
use ts_rs::TS;

pub mod content;
#[cfg(any(test, feature = "mobile-reminders"))]
pub mod delivery;
mod room_changes;

pub const REMINDER_GRACE_SECONDS: i64 = 5 * 60;

pub const FIRED_TTL_SECONDS: i64 = 3 * 24 * 60 * 60;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub enum NotificationPriority {
    Class,
    Exam,
    Deadline,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct NotificationItem {
    pub key: String,
    pub at: String,
    pub title: String,
    pub body: String,
    pub deep_link: String,
    pub priority: NotificationPriority,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct NotificationPlan {
    pub from: String,
    pub through: String,
    pub items: Vec<NotificationItem>,
}

pub fn notification_plan(
    workspace: &Workspace,
    school: &SchoolReads,
    now: DateTime<FixedOffset>,
    horizon: DateTime<FixedOffset>,
) -> Result<NotificationPlan, RuleError> {
    notification_plan_with_tracked(workspace, school, now, horizon, &BTreeSet::new())
}

/// Include the current business reminder for each tracked key even outside
/// the registration window. An OS request can still be pending past grace,
/// and a delivered reminder can move beyond the current scheduling horizon.
fn notification_plan_with_tracked(
    workspace: &Workspace,
    school: &SchoolReads,
    now: DateTime<FixedOffset>,
    horizon: DateTime<FixedOffset>,
    tracked: &BTreeSet<&str>,
) -> Result<NotificationPlan, RuleError> {
    let days = planned_days(now, horizon)?;
    let preferences = &workspace.settings.notifications;
    if !(1..=10080).contains(&preferences.exam_lead_minutes) {
        return Err(RuleError::InvalidInput(
            "Exam reminder time must be between 1 minute and 7 days.".into(),
        ));
    }

    let planner = ReminderPlanner {
        workspace,
        school,
        preferences,
        now,
        horizon,
        tracked,
        japanese: workspace.settings.language() == ContentLanguage::Ja,
    };
    let mut items = Vec::new();
    if preferences.classes || preferences.exams {
        items.extend(planner.session_reminders(days)?);
    }
    if preferences.classes {
        items.extend(room_changes::notices(workspace, school, now, horizon));
    }
    if preferences.assignments {
        items.extend(planner.assignment_reminders());
    }

    items.sort_by(|a, b| a.at.cmp(&b.at).then(a.key.cmp(&b.key)));
    Ok(NotificationPlan {
        from: now.to_rfc3339(),
        through: horizon.to_rfc3339(),
        items,
    })
}

/// The first and the last day in Japan that a plan from `now` to `horizon`
/// covers.
fn planned_days(
    now: DateTime<FixedOffset>,
    horizon: DateTime<FixedOffset>,
) -> Result<(NaiveDate, NaiveDate), RuleError> {
    if horizon < now {
        return Err(RuleError::InvalidInput("notification horizon must not precede now".into()));
    }
    let first = parse_civil_date(&tokyo_date(now))?;
    let last = parse_civil_date(&tokyo_date(horizon))?;
    if (last - first).num_days() > 366 {
        return Err(RuleError::InvalidInput("notification horizon is too long".into()));
    }
    Ok((first, last))
}

/// The person's records and choices, and the reminders one plan holds.
struct ReminderPlanner<'a> {
    workspace: &'a Workspace,
    school: &'a SchoolReads,
    preferences: &'a Notifications,
    now: DateTime<FixedOffset>,
    horizon: DateTime<FixedOffset>,
    /// The keys whose reminder the plan holds whenever it is due.
    tracked: &'a BTreeSet<&'a str>,
    japanese: bool,
}

impl ReminderPlanner<'_> {
    fn holds(&self, key: &str, at: DateTime<FixedOffset>) -> bool {
        (self.now..=self.horizon).contains(&at) || self.tracked.contains(key)
    }

    /// The classes of the quarter on screen, and the exams of every quarter.
    fn session_reminders(
        &self,
        days: (NaiveDate, NaiveDate),
    ) -> Result<Vec<NotificationItem>, RuleError> {
        let tracked = self.tracked.iter();
        let tracked: BTreeSet<_> = tracked
            .filter_map(|key| key.strip_prefix("class:"))
            .collect();
        let dates = self.session_dates(days, &tracked);
        let shown_term = reminder_term(self.workspace);

        let mut items = Vec::new();
        for term in self.session_terms(&shown_term, &dates)? {
            let sessions = CourseSessions::for_term(self.workspace, self.school, &term)?;
            let tracked_exams = self.tracked_exam_dates(&term, &dates, &tracked);
            for date in dates.union(&tracked_exams) {
                let options = AgendaOptions {
                    include_personal: false,
                    include_cancelled_courses: false,
                };
                for block in sessions.agenda_on(date, options)? {
                    if let Some(priority) = self.session_priority(&block, term == shown_term) {
                        items.extend(self.session_reminder(&block, priority)?);
                    }
                }
            }
        }
        Ok(items)
    }

    /// The days whose sessions can remind within the plan, and those of the
    /// `tracked` sessions.
    fn session_dates(
        &self,
        (first, last): (NaiveDate, NaiveDate),
        tracked: &BTreeSet<&str>,
    ) -> BTreeSet<String> {
        let preferences = self.preferences;
        let lead = i64::from(
            preferences
                .class_lead_minutes
                .max(preferences.exam_lead_minutes),
        );
        let last = (last - first).num_days() + (lead + 1439) / 1440 + 1;
        let days = (0..=last).map(|offset| (first + Duration::days(offset)).to_string());
        let mut dates: BTreeSet<_> = days.collect();
        if tracked.is_empty() {
            return dates;
        }

        let own_dates = tracked.iter().filter_map(|key| key_date(key));
        dates.extend(own_dates.map(str::to_owned));
        let changes = rows::visible(&self.workspace.schedule_overrides).map(|row| &row.change);
        let of_tracked = changes.filter(|change| tracked.contains(change.target_key.as_str()));
        dates.extend(of_tracked.filter_map(|change| Some(change.session_date()?.to_owned())));
        // A tracked class the person's records moved shows on another day.
        let lessons = recorded_lessons(self.workspace).into_iter();
        let moved = lessons.filter(|lesson| lesson.shown != lesson.from);
        dates.extend(moved.map(|lesson| lesson.shown.to_string()));
        dates
    }

    fn session_terms(
        &self,
        shown_term: &str,
        dates: &BTreeSet<String>,
    ) -> Result<BTreeSet<String>, RuleError> {
        let mut terms = BTreeSet::from([shown_term.to_owned()]);
        if let (true, Some(first), Some(last)) =
            (self.preferences.exams, dates.first(), dates.last())
        {
            terms.extend(exam_terms_reaching(self.workspace, self.school, first, last)?);
        }
        Ok(terms)
    }

    /// The days the exam timetable has the `tracked` exams of `term` on now.
    fn tracked_exam_dates(
        &self,
        term: &str,
        dates: &BTreeSet<String>,
        tracked: &BTreeSet<&str>,
    ) -> BTreeSet<String> {
        let published = published_sessions_by_date(self.workspace, self.school, term, |exam| {
            dates.contains(&exam.date) || tracked.contains(exam.key())
        });
        let days = published
            .into_iter()
            .filter(|(_, exams)| exams.iter().any(|exam| tracked.contains(exam.key.as_str())));
        days.map(|(date, _)| date).collect()
    }

    /// What a session reminds as; none for one that does not remind.
    fn session_priority(
        &self,
        block: &Occurrence,
        on_screen: bool,
    ) -> Option<NotificationPriority> {
        if block.cancelled == Some(true) {
            return None;
        }
        let as_exam = match block.kind {
            // With quizzes switched off, a quiz reminds like its class.
            OccurrenceKind::Exam => block.quiz != Some(true) || self.preferences.quizzes,
            OccurrenceKind::Course => false,
            OccurrenceKind::Event => return None,
        };
        if as_exam {
            self.preferences.exams.then_some(NotificationPriority::Exam)
        } else {
            (self.preferences.classes && on_screen).then_some(NotificationPriority::Class)
        }
    }

    fn session_reminder(
        &self,
        block: &Occurrence,
        priority: NotificationPriority,
    ) -> Result<Option<NotificationItem>, RuleError> {
        let lead = match priority {
            NotificationPriority::Exam => self.preferences.exam_lead_minutes,
            _ => self.preferences.class_lead_minutes,
        };
        let start =
            DateTime::parse_from_rfc3339(&format!("{}T{}:00+09:00", block.date, block.start_time))
                .map_err(|_| {
                    RuleError::Compatibility("schedule contains an invalid start time".into())
                })?;
        let at = start - Duration::minutes(lead.into());
        let key = format!("class:{}", block.key);
        if !self.holds(&key, at) {
            return Ok(None);
        }

        let starts = if self.japanese {
            format!("{lead}分後に開始")
        } else {
            format!("Starts in {lead} min")
        };
        let mut body = format!("{starts} · {}", block.start_time);
        if !block.room_label.is_empty() {
            body = format!("{body} · {}", block.room_label);
        }
        Ok(Some(NotificationItem {
            key,
            at: at.to_rfc3339(),
            title: self.session_title(block),
            body,
            deep_link: "/today".into(),
            priority,
        }))
    }

    fn session_title(&self, block: &Occurrence) -> String {
        if block.kind != OccurrenceKind::Exam {
            return block.title.clone();
        }
        let label = match (block.quiz == Some(true), self.japanese) {
            (true, true) => "小テスト",
            (true, false) => "Quiz",
            (false, true) => "試験",
            (false, false) => "Exam",
        };
        format!("{label} · {}", block.title)
    }

    /// One reminder of each open assignment for every time before its deadline
    /// the person chose.
    fn assignment_reminders(&self) -> Vec<NotificationItem> {
        let mut items = Vec::new();
        let assignments = rows::visible(&self.workspace.assignments);
        for assignment in assignments.filter(|row| open_assignment(row)) {
            let Some(due) = due_at(assignment) else {
                continue;
            };
            let id = &assignment.meta.id;
            let mut courses = self.workspace.courses.iter();
            let course = courses.find(|course| course.meta.id == assignment.course_id);
            let course = course.filter(|course| !course.title.is_empty());
            for &lead in &self.preferences.assignment_lead_minutes {
                let at = due - Duration::minutes(lead.into());
                let key = format!("assignment:{id}:{lead}");
                if !self.holds(&key, at) {
                    continue;
                }
                let left = self.time_left(lead);
                items.push(NotificationItem {
                    key,
                    at: at.to_rfc3339(),
                    title: assignment.title.clone(),
                    body: match course {
                        Some(course) => format!("{left} · {}", course.title),
                        None => left,
                    },
                    deep_link: format!("/assignments/{id}"),
                    priority: NotificationPriority::Deadline,
                });
            }
        }
        items
    }

    /// The `minutes` left before a deadline, in hours where they are whole.
    fn time_left(&self, minutes: u32) -> String {
        let hours = minutes.is_multiple_of(60).then_some(minutes / 60);
        match (hours, self.japanese) {
            (Some(hours), true) => format!("締切まで{hours}時間"),
            (None, true) => format!("締切まで{minutes}分"),
            (Some(1), false) => "Due in 1 hour".into(),
            (Some(hours), false) => format!("Due in {hours} hours"),
            (None, false) if minutes == 1 => "Due in 1 minute".into(),
            (None, false) => format!("Due in {minutes} minutes"),
        }
    }
}

/// The term whose timetable Today shows: the current quarter once any course
/// belongs to it (including a 3Q–4Q course added in 3Q), else the selected one.
pub(crate) fn reminder_term(workspace: &Workspace) -> String {
    let current = &workspace.current_term;
    if !term_courses(workspace, current).is_empty() {
        current.clone()
    } else {
        workspace.selected_term.clone()
    }
}

fn open_assignment(row: &Assignment) -> bool {
    row.hidden != Some(true) && !assignment_finished(row) && row.due_at.is_some()
}

/// The changes a reminder plan is computed from.
pub const REMINDER_FIELDS: &[WorkspaceChange] = &[
    WorkspaceChange::Courses,
    WorkspaceChange::Registrations,
    WorkspaceChange::Finder,
    WorkspaceChange::Calendar,
    WorkspaceChange::Materials,
    WorkspaceChange::Assignments,
    WorkspaceChange::Plans,
    WorkspaceChange::Events,
    WorkspaceChange::Subscriptions,
    WorkspaceChange::Settings,
    WorkspaceChange::Exams,
];
