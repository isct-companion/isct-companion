//! Which reminders are due when. Delivering them, and keeping which were, is
//! the reminder services'.
use crate::error::RuleError;
use crate::schedule::course_scope::term_courses;
use crate::schedule::exams::{exam_terms_reaching, published_sessions_by_date};
use crate::schedule::occurrence::{
    key_date, session_date, AgendaOptions, CourseSessions, OccurrenceKind,
};
use crate::schedule::school_reads::SchoolReads;
use crate::schedule::tasks::{assignment_submitted, due_at};
use crate::text::locale::ContentLanguage;
use crate::workspace::changes::WorkspaceChange;
use crate::workspace::contracts::Course;
use crate::workspace::dates::{parse_civil_date, tokyo_date};
use crate::workspace::notifications::{assignment_lead_minutes, notification_preferences};
use crate::workspace::records::{array, text, visible};
use crate::workspace::rows;
use chrono::{DateTime, Duration, FixedOffset};
use serde::{Deserialize, Serialize};
use serde_json::Value;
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
    workspace: &Value,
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
    workspace: &Value,
    school: &SchoolReads,
    now: DateTime<FixedOffset>,
    horizon: DateTime<FixedOffset>,
    tracked: &BTreeSet<&str>,
) -> Result<NotificationPlan, RuleError> {
    if horizon < now {
        return Err(RuleError::InvalidInput(
            "notification horizon must not precede now".into(),
        ));
    }
    let start_date = parse_civil_date(&tokyo_date(now))?;
    let through_date = parse_civil_date(&tokyo_date(horizon))?;
    let days = (through_date - start_date).num_days();
    if days > 366 {
        return Err(RuleError::InvalidInput(
            "notification horizon is too long".into(),
        ));
    }
    let language = ContentLanguage::of(workspace);
    let japanese = language == ContentLanguage::Ja;
    let settings = workspace
        .pointer("/settings/notifications")
        .unwrap_or(&Value::Null);
    let assignment_leads = assignment_lead_minutes(settings)?;
    let mut items = Vec::new();
    let preferences = notification_preferences(settings);
    let (classes, exams) = (preferences.classes, preferences.exams);
    let (class_lead, exam_lead) = (
        preferences.class_lead_minutes,
        preferences.exam_lead_minutes,
    );
    if !(1..=10080).contains(&exam_lead) {
        return Err(RuleError::InvalidInput(
            "Exam reminder time must be between 1 minute and 7 days.".into(),
        ));
    }
    let quizzes = preferences.quizzes;
    if classes || exams {
        let class_keys: BTreeSet<_> = tracked
            .iter()
            .filter_map(|key| key.strip_prefix("class:"))
            .collect();
        let mut dates: BTreeSet<_> = (0..=days + (class_lead.max(exam_lead) + 1439) / 1440 + 1)
            .map(|offset| (start_date + Duration::days(offset)).to_string())
            .collect();
        dates.extend(
            class_keys
                .iter()
                .filter_map(|key| key_date(key))
                .map(str::to_owned),
        );
        if !class_keys.is_empty() {
            dates.extend(
                array(workspace, "scheduleOverrides")
                    .iter()
                    .filter(|row| visible(row))
                    .filter_map(|row| {
                        let key = text(row, "targetKey")?;
                        if class_keys.contains(key) {
                            session_date(row).map(str::to_owned)
                        } else {
                            None
                        }
                    }),
            );
        }
        let term = reminder_term(workspace);
        let mut terms = std::collections::BTreeSet::from([term.clone()]);
        if exams {
            if let (Some(first), Some(last)) = (dates.first(), dates.last()) {
                terms.extend(exam_terms_reaching(workspace, school, first, last)?);
            }
        }
        for source_term in terms {
            let sessions = CourseSessions::new(workspace, &school.rooms, &source_term)?;
            let published = published_sessions_by_date(workspace, school, &source_term);
            let published_dates = published.iter().filter_map(|(date, exams)| {
                exams
                    .iter()
                    .any(|exam| class_keys.contains(exam.key.as_str()))
                    .then_some(date)
            });
            let source_dates: BTreeSet<_> = dates.iter().chain(published_dates).collect();
            for date in source_dates {
                for block in sessions.agenda_on(
                    date,
                    published.get(date).map(Vec::as_slice).unwrap_or_default(),
                    AgendaOptions {
                        include_personal: false,
                        include_cancelled_courses: false,
                    },
                )? {
                    if block.cancelled == Some(true)
                        || !matches!(block.kind, OccurrenceKind::Course | OccurrenceKind::Exam)
                    {
                        continue;
                    }
                    // With quizzes switched off, a quiz reminds like its class.
                    let quiz = block.quiz == Some(true);
                    let is_exam = block.kind == OccurrenceKind::Exam && (!quiz || quizzes);
                    if (is_exam && !exams) || (!is_exam && (!classes || source_term != term)) {
                        continue;
                    }
                    let lead = if is_exam { exam_lead } else { class_lead };
                    let start = DateTime::parse_from_rfc3339(&format!(
                        "{}T{}:00+09:00",
                        block.date, block.start_time
                    ))
                    .map_err(|_| {
                        RuleError::Compatibility("schedule contains an invalid start time".into())
                    })?;
                    let at = start - Duration::minutes(lead);
                    let key = format!("class:{}", block.key);
                    if !(now..=horizon).contains(&at) && !tracked.contains(key.as_str()) {
                        continue;
                    }
                    let title = if block.kind == OccurrenceKind::Exam {
                        let label = match (quiz, japanese) {
                            (true, true) => "小テスト",
                            (true, false) => "Quiz",
                            (false, true) => "試験",
                            (false, false) => "Exam",
                        };
                        format!("{label} · {}", block.title)
                    } else {
                        block.title.clone()
                    };
                    let body = format!(
                        "{} · {}{}",
                        if japanese {
                            format!("{}分後に開始", lead)
                        } else {
                            format!("Starts in {lead} min")
                        },
                        block.start_time,
                        if block.room_label.is_empty() {
                            String::new()
                        } else {
                            format!(" · {}", block.room_label)
                        }
                    );
                    items.push(NotificationItem {
                        key,
                        at: at.to_rfc3339(),
                        title,
                        body,
                        deep_link: "/today".into(),
                        priority: if is_exam {
                            NotificationPriority::Exam
                        } else {
                            NotificationPriority::Class
                        },
                    });
                }
            }
        }
    }
    if classes {
        items.extend(room_changes::notices(
            workspace, school, language, now, horizon,
        ));
    }
    if preferences.assignments {
        for assignment in array(workspace, "assignments")
            .iter()
            .filter(|row| open_assignment(row))
        {
            let Some(due) = due_at(assignment) else {
                continue;
            };
            let course_title = text(assignment, "courseId")
                .and_then(|id| {
                    array(workspace, "courses")
                        .iter()
                        .find(|c| text(c, "id") == Some(id))
                })
                .and_then(rows::read::<Course>)
                .map(|course| {
                    let names = course.names.as_ref();
                    names
                        .and_then(|names| names.title.pick(language).map(str::to_owned))
                        .unwrap_or(course.title)
                })
                .unwrap_or_default();
            for &lead in &assignment_leads {
                let at = due - Duration::minutes(lead);
                let key = format!(
                    "assignment:{}:{lead}",
                    text(assignment, "id").unwrap_or_default()
                );
                if !(now..=horizon).contains(&at) && !tracked.contains(key.as_str()) {
                    continue;
                }
                let lead_text = if japanese {
                    if lead % 60 == 0 {
                        format!("締切まで{}時間", lead / 60)
                    } else {
                        format!("締切まで{lead}分")
                    }
                } else if lead % 60 == 0 {
                    let hours = lead / 60;
                    format!(
                        "Due in {hours} {}",
                        if hours == 1 { "hour" } else { "hours" }
                    )
                } else {
                    format!(
                        "Due in {lead} {}",
                        if lead == 1 { "minute" } else { "minutes" }
                    )
                };
                items.push(NotificationItem {
                    key,
                    at: at.to_rfc3339(),
                    title: text(assignment, "title").unwrap_or_default().into(),
                    body: if course_title.is_empty() {
                        lead_text
                    } else {
                        format!("{lead_text} · {course_title}")
                    },
                    deep_link: format!(
                        "/assignments/{}",
                        text(assignment, "id").unwrap_or_default()
                    ),
                    priority: NotificationPriority::Deadline,
                });
            }
        }
    }
    items.sort_by(|a, b| a.at.cmp(&b.at).then(a.key.cmp(&b.key)));
    Ok(NotificationPlan {
        from: now.to_rfc3339(),
        through: horizon.to_rfc3339(),
        items,
    })
}

/// The term whose timetable Today shows: the current quarter once any course
/// belongs to it (including a 3Q–4Q course added in 3Q), else the selected one.
pub(crate) fn reminder_term(workspace: &Value) -> String {
    let current = text(workspace, "currentTerm").unwrap_or_default();
    if !term_courses(workspace, current).is_empty() {
        current.into()
    } else {
        text(workspace, "selectedTerm").unwrap_or(current).into()
    }
}

fn open_assignment(row: &Value) -> bool {
    visible(row)
        && row.get("hidden").and_then(Value::as_bool) != Some(true)
        && !assignment_submitted(row)
        && text(row, "dueAt").is_some()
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
