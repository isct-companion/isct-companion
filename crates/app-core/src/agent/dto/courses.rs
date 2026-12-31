//! The person's courses, with what the LMS holds of them, and weekly events.
use super::{all, FolderFile};
use app_rules::{text::html::plain_text, workspace::contracts};
use schemars::JsonSchema;
use serde::Serialize;

/// A weekly meeting of a course: a template. It does not say what is held
/// on a given date (holidays, cancellations, moved classes, exams); the
/// `schedule` tool answers that.
#[derive(Clone, Debug, Default, Serialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
pub(in crate::agent) struct Meeting {
    /// 1 = Monday … 7 = Sunday.
    pub days: Vec<u8>,
    pub periods: Vec<u8>,
    /// HH:MM, Japan time.
    pub(crate) start_time: String,
    pub(crate) end_time: String,
    pub room: String,
    /// The quarters it applies to, when not every quarter of the course.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) term_ids: Option<Vec<String>>,
    /// First date it applies, YYYY-MM-DD; absent means from the quarter's start.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) valid_from: Option<String>,
    /// Last date it applies; absent means to the quarter's end.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) valid_to: Option<String>,
}

impl From<&contracts::Meeting> for Meeting {
    fn from(meeting: &contracts::Meeting) -> Self {
        Self {
            days: meeting.days.clone(),
            periods: meeting.periods.clone(),
            start_time: meeting.start_time.clone(),
            end_time: meeting.end_time.clone(),
            room: meeting.room.clone(),
            term_ids: meeting.term_ids.clone(),
            valid_from: meeting.valid_from.clone(),
            valid_to: meeting.valid_to.clone(),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
pub(in crate::agent) struct Course {
    pub id: String,
    /// With `id`, what `save_course` edits, as its `version`; a course that
    /// changed since is refused.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) edit_version: Option<String>,
    /// YYYY-nQ.
    pub term_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) offering_id: Option<String>,
    pub code: String,
    pub title: String,
    pub(crate) instructor: String,
    pub(crate) credits: f64,
    pub(crate) instruction_language: String,
    pub(crate) meetings: Vec<Meeting>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

impl From<&contracts::Course> for Course {
    fn from(course: &contracts::Course) -> Self {
        Self {
            id: course.meta.id.clone(),
            edit_version: course.meta.edit_version.clone(),
            term_id: course.term_id.clone(),
            offering_id: course.offering_id.clone(),
            code: course.code.clone(),
            title: course.title.clone(),
            instructor: course.instructor.clone(),
            credits: course.credits,
            instruction_language: course.instruction_language.as_str().to_owned(),
            meetings: all(&course.meetings),
            url: course.url.clone(),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
pub(in crate::agent) struct Assignment {
    pub id: String,
    pub course_id: String,
    pub title: String,
    /// The instructions, as plain text.
    pub details: String,
    /// RFC 3339 with offset.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) due_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) source_url: Option<String>,
    /// The LMS state: unknown, open, submitted or graded.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) submission: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) submission_status: Option<String>,
    /// The grade as the LMS displays it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) grade: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pinned: Option<bool>,
    /// When the person marked it done, if they did; the LMS does not know it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) completed_at: Option<String>,
}

impl From<&contracts::Assignment> for Assignment {
    fn from(assignment: &contracts::Assignment) -> Self {
        Self {
            id: assignment.meta.id.clone(),
            course_id: assignment.course_id.clone(),
            title: assignment.title.clone(),
            details: plain_text(&assignment.details),
            due_at: assignment.due_at.clone(),
            source_url: assignment.source_url.clone(),
            submission: assignment
                .submission
                .map(|submission| submission.as_str().to_owned()),
            submission_status: assignment.submission_status.clone(),
            grade: assignment.grade.clone(),
            pinned: assignment.pinned,
            completed_at: assignment.completed_at.clone(),
        }
    }
}

/// One LMS item of a course: a page, file, link, folder or video.
#[derive(Clone, Debug, Default, Serialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
pub(in crate::agent) struct LmsItem {
    pub id: String,
    pub session: i32,
    pub title: String,
    /// pdf, link or video.
    #[serde(rename = "type")]
    pub(crate) item_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) section_number: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) section_title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub module: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) resource_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) folder_files: Option<Vec<FolderFile>>,
    /// The page body, as plain text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
}

impl From<&contracts::Material> for LmsItem {
    fn from(item: &contracts::Material) -> Self {
        let text = item.body_html.as_deref().map(plain_text);
        let mut parts = vec![text.unwrap_or_default()];
        for post in item.forum_posts.iter().flatten() {
            parts.push(post.title.clone());
            parts.push(post.posted_at.clone().unwrap_or_default());
            parts.push(plain_text(&post.body_html));
        }
        parts.retain(|part| !part.is_empty());
        let files = item.folder_files.as_ref().filter(|files| !files.is_empty());
        Self {
            id: item.meta.id.clone(),
            session: item.session,
            title: item.title.clone(),
            item_type: item.material_type.clone(),
            section_number: item.section_number,
            section_title: item.section_title.clone(),
            module: item.module.clone(),
            url: item.url.clone(),
            resource_url: item.resource_url.clone(),
            folder_files: files.map(all),
            body: (!parts.is_empty()).then(|| parts.join("\n\n")),
        }
    }
}

/// The dates an intensive course (集中講義) meets on.
#[derive(Clone, Debug, Default, Serialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
pub(in crate::agent) struct Intensive {
    pub id: String,
    /// With `id`, what `save_intensive_schedule` edits: its `version`.
    pub(crate) edit_version: String,
    pub from: String,
    pub to: String,
    /// The first and last teaching period of an ordinary day.
    pub periods: [u8; 2],
    pub days: Vec<IntensiveDay>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub room: Option<String>,
}

impl From<&contracts::IntensiveSchedule> for Intensive {
    fn from(schedule: &contracts::IntensiveSchedule) -> Self {
        let days = schedule.days.iter().flatten();
        let days = days.map(|day| IntensiveDay {
            date: day.date.clone(),
            periods: day.periods.map(<[u8; 2]>::from),
        });
        Self {
            id: schedule.meta.id.clone(),
            edit_version: schedule.meta.edit_version.clone().unwrap_or_default(),
            from: schedule.from.clone(),
            to: schedule.to.clone(),
            periods: schedule.periods.into(),
            days: days.collect(),
            room: schedule.room.clone(),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
pub(in crate::agent) struct IntensiveDay {
    pub date: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub periods: Option<[u8; 2]>,
}

/// A weekly personal event: a template, like a course meeting.
#[derive(Clone, Debug, Default, Serialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
pub(in crate::agent) struct Event {
    pub id: String,
    pub term_id: String,
    pub title: String,
    /// 1 = Monday … 7 = Sunday.
    pub days: Vec<u8>,
    pub(crate) start_time: String,
    pub(crate) end_time: String,
    pub room: String,
}

impl From<&contracts::PersonalEvent> for Event {
    fn from(event: &contracts::PersonalEvent) -> Self {
        Self {
            id: event.meta.id.clone(),
            term_id: event.term_id.clone(),
            title: event.title.clone(),
            days: event.days.clone(),
            start_time: event.start_time.clone(),
            end_time: event.end_time.clone(),
            room: event.room.clone(),
        }
    }
}
