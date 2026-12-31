//! What tools answer. Each type lists the fields an agent gets of a stored
//! record: sync bookkeeping, and any field the store adds later, never reaches
//! a client unless it is named here. School HTML
//! arrives as plain text.
use super::AgentError;
use app_rules::{
    schedule::{
        alternation,
        calendar::CalendarState,
        exams,
        occurrence::{self, problems},
    },
    text::{html::plain_text, locale::Localized},
    views::timetable,
    workspace::{contracts, school_records},
};
use schemars::JsonSchema;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{json, Value};

/// The named fields of `row`.
pub(super) fn pick<T: DeserializeOwned>(row: &Value) -> Result<T, AgentError> {
    T::deserialize(row).map_err(|error| AgentError::Compatibility(error.to_string()))
}

/// Each record as a tool answers it.
pub(super) fn all<'a, R: 'a, T: From<&'a R>>(records: impl IntoIterator<Item = &'a R>) -> Vec<T> {
    records.into_iter().map(T::from).collect()
}

/// Text in the school's languages.
#[derive(Clone, Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(default)]
pub(super) struct Text {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ja: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) en: Option<String>,
}

impl From<&Localized> for Text {
    fn from(text: &Localized) -> Self {
        Self {
            ja: text.ja.clone(),
            en: text.en.clone(),
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(default)]
pub(super) struct Credits {
    pub(crate) lecture: f64,
    pub(crate) exercise: f64,
    pub(crate) lab: f64,
}

impl From<&contracts::CreditSplit> for Credits {
    fn from(credits: &contracts::CreditSplit) -> Self {
        Self {
            lecture: credits.lecture,
            exercise: credits.exercise,
            lab: credits.lab,
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
/// A weekly meeting of a course: a template. It does not say what is held
/// on a given date (holidays, cancellations, moved classes, exams); the
/// `schedule` tool answers that.
pub(super) struct Meeting {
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

#[derive(Clone, Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Course {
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

#[derive(Clone, Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Assignment {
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
            submission: assignment.submission.clone(),
            submission_status: assignment.submission_status.clone(),
            grade: assignment.grade.clone(),
            pinned: assignment.pinned,
            completed_at: assignment.completed_at.clone(),
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(default)]
pub(super) struct FolderFile {
    pub name: String,
    pub url: String,
}

impl From<&contracts::FolderFile> for FolderFile {
    fn from(file: &contracts::FolderFile) -> Self {
        Self {
            name: file.name.clone(),
            url: file.url.clone(),
        }
    }
}

/// One LMS item of a course: a page, file, link, folder or video.
#[derive(Clone, Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct LmsItem {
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
#[derive(Clone, Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Intensive {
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

#[derive(Clone, Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct IntensiveDay {
    pub date: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub periods: Option<[u8; 2]>,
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

/// A weekly personal event: a template, like a course meeting.
#[derive(Clone, Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Event {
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

/// A date's school-calendar state: a personal exception, or a holiday,
/// no-class, break or replacement day.
#[derive(Clone, Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct CalendarDay {
    pub date: String,
    #[serde(rename = "type")]
    pub(crate) day_type: String,
    /// Plain text, or `{ja, en}`.
    pub label: Value,
    /// The weekday whose timetable runs, 1 = Monday.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) replacement_day: Option<u8>,
}

impl From<&CalendarState> for CalendarDay {
    fn from(state: &CalendarState) -> Self {
        Self {
            date: state.date().to_owned(),
            day_type: state.day_type().to_owned(),
            label: state.label().into(),
            replacement_day: state.replacement_day(),
        }
    }
}

/// An entry of the school's important-dates list covering a date.
#[derive(Clone, Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct ImportantDate {
    pub(crate) start_date: String,
    pub(crate) end_date: String,
    pub label: Text,
    pub(crate) category: String,
}

/// One date as Core computes it for the app's calendar, with every personal
/// change applied: marks, cancellations, moved or edited classes, published
/// exams, holidays and replacement days.
#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Day {
    pub date: String,
    /// The weekly class pattern stops on this date (holiday, break, outside
    /// teaching weeks) and no class or exam is held. Personal events may
    /// still fall on it.
    pub(crate) no_classes: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) calendar_notice: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub calendar: Option<CalendarDay>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) important_dates: Vec<ImportantDate>,
    pub occurrences: Vec<Occurrence>,
}

impl Day {
    pub(crate) fn from_agenda(agenda: timetable::DatedAgenda) -> Result<Self, AgentError> {
        let timetable::DatedAgenda {
            date,
            occurrences,
            calendar_state,
            important_dates,
            no_classes,
            calendar_notice,
            exam_period: _,
        } = agenda;
        Ok(Self {
            date,
            no_classes,
            calendar_notice,
            calendar: calendar_state.as_ref().map(CalendarDay::from),
            important_dates: pick(&json!(important_dates))?,
            occurrences: occurrences.into_iter().map(Occurrence::from).collect(),
        })
    }
}

/// One class, exam or personal event on one date.
#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Occurrence {
    /// This one session: stable across reads, and the key personal marks use.
    pub key: String,
    /// The course, personal event or exam record it comes from.
    pub id: String,
    /// course, exam (a published exam, or a class the person marked as an
    /// exam or quiz) or event (a weekly personal event).
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub course_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub term_id: Option<String>,
    pub date: String,
    pub title: String,
    /// The course code.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    pub room: String,
    /// HH:MM, Japan time.
    pub(crate) start_time: String,
    pub(crate) end_time: String,
    /// Set when it ends on a later date than `date`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) end_date: Option<String>,
    /// Cancelled (休講) by the school or the person; kept so it can be
    /// explained, but it is not held.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub cancelled: bool,
    /// An exam block the person marked as a quiz (小テスト).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) quiz: bool,
    /// The person changed its date, time or room.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) overridden: bool,
    /// The published exam changed after the person corrected it, or left the
    /// exam timetable; the person's values stay until they choose.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) source_changed: bool,
    /// The course's usual rooms when this exam needs a location notice.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usual_room: Option<String>,
    /// A course only planned for its quarter, with no registration there.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) planned: bool,
    /// It overlaps another class or exam.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub conflict: bool,
    /// The keys of what it overlaps.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) conflict_with: Vec<String>,
    /// 物理学演習・実験, which meets in turns.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) alternation: Option<Alternation>,
}

impl From<occurrence::Occurrence> for Occurrence {
    fn from(occurrence: occurrence::Occurrence) -> Self {
        // Every field is named, so a field Core adds stops the build until
        // it is shown here or left out on purpose.
        let occurrence::Occurrence {
            key,
            id,
            kind,
            course_id,
            term_id,
            date,
            title,
            subtitle,
            room: _,
            room_label,
            room_place: _,
            start_time,
            end_time,
            end_date,
            color: _,
            conflict,
            dim: _,
            cancelled,
            periods: _,
            conflict_with,
            overridden,
            alternation,
            planned,
            quiz,
            source_changed,
            usual_room,
            grid: _,
            mark: _,
            room_editable: _,
        } = occurrence;
        Self {
            key,
            id,
            kind: wire_name(&kind),
            course_id,
            term_id,
            date,
            title,
            code: subtitle,
            room: room_label,
            start_time,
            end_time,
            end_date,
            cancelled: cancelled == Some(true),
            quiz: quiz == Some(true),
            overridden: overridden == Some(true),
            source_changed: source_changed == Some(true),
            usual_room,
            planned: planned == Some(true),
            conflict: conflict == Some(true),
            conflict_with: conflict_with.unwrap_or_default(),
            alternation: alternation.map(Alternation::from),
        }
    }
}

/// The turns of a 物理学演習・実験 class on one date.
#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Alternation {
    /// Who meets on this date: red, white or all.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub turn: Option<String>,
    /// Isct-Data publishes this class's sessions.
    pub scheduled: bool,
    /// The person's group, red or white, once chosen.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// orientation, exercise, lab, exam or no-class.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    /// The published session number, such as "3Q-1".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub number: Option<String>,
    /// The 演習 and 実験 sharing this block, exercise first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) pair: Vec<PairedCourse>,
}

impl From<alternation::Alternation> for Alternation {
    fn from(alternation: alternation::Alternation) -> Self {
        let alternation::Alternation {
            turn,
            scheduled,
            group,
            session,
            number,
            pair,
        } = alternation;
        Self {
            turn: turn.as_ref().map(wire_name),
            scheduled,
            group: group.as_ref().map(wire_name),
            session,
            number,
            pair: pair
                .unwrap_or_default()
                .into_iter()
                .map(PairedCourse::from)
                .collect(),
        }
    }
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct PairedCourse {
    pub course_id: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    pub room: String,
    /// This course's own meeting, which may be shorter than the block.
    pub(crate) start_time: String,
    pub(crate) end_time: String,
}

impl From<alternation::PairedCourse> for PairedCourse {
    fn from(course: alternation::PairedCourse) -> Self {
        let alternation::PairedCourse {
            course_id,
            title,
            code,
            room_label,
            color: _,
            start_time,
            end_time,
        } = course;
        Self {
            course_id,
            title,
            code,
            room: room_label,
            start_time,
            end_time,
        }
    }
}

/// A stored plan or override Core could not apply. The rest of the schedule
/// is computed without it, so an answer with problems is still complete for
/// everything else.
#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct ScheduleProblem {
    /// assignment, course, courseMeeting, event, intensiveSchedule, placement
    /// or scheduleOverride.
    pub kind: String,
    pub id: String,
    pub title: String,
    pub message: String,
}

impl From<problems::ScheduleProblem> for ScheduleProblem {
    fn from(problem: problems::ScheduleProblem) -> Self {
        let problems::ScheduleProblem { kind, id, title, message } = problem;
        Self {
            kind: wire_name(&kind),
            id,
            title,
            message,
        }
    }
}

/// One exam or quiz of a quarter, from the unified exam list: the exam
/// timetable with the person's corrections, and the class sessions the
/// person marked as an exam or quiz. Entries without a course or a time are
/// kept; the calendar cannot place them, but they exist.
#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Exam {
    pub id: String,
    /// The exam's key; a marked session's key is the session's.
    pub key: String,
    /// exam, quiz, or class (a class the exam timetable lists in the exam
    /// period).
    pub kind: String,
    /// published (the exam timetable) or session (a marked class).
    pub origin: String,
    pub term: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub course_id: Option<String>,
    /// The course came from code matching, not from the person's link.
    pub(crate) auto_linked: bool,
    pub code: String,
    pub title: String,
    /// The date in effect, after the person's correction.
    pub date: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) start_time: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) end_time: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub periods: Option<[u8; 2]>,
    pub room: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    /// scheduled or cancelled.
    pub status: String,
    /// The published facts, before the person's corrections.
    pub source: ExamSchedule,
    /// Date, time, room or title differs from the published record.
    pub edited: bool,
    /// The person's mark (exam, quiz, cancelled, class), which outranks the
    /// published kind and status.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mark: Option<String>,
    /// The published record moved away from what the person corrected, or
    /// left the timetable.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conflict: Option<ExamConflict>,
}

impl From<exams::ExamView> for Exam {
    fn from(exam: exams::ExamView) -> Self {
        let exams::ExamView {
            id,
            key,
            kind,
            origin,
            term,
            course_id,
            auto_linked,
            code,
            title,
            date,
            start_time,
            end_time,
            periods,
            room: _,
            room_label,
            room_place: _,
            notes,
            color: _,
            status,
            source,
            edited,
            mark,
            conflict,
        } = exam;
        Self {
            id,
            key,
            kind,
            origin,
            term,
            course_id,
            auto_linked,
            code,
            title,
            date,
            start_time,
            end_time,
            periods,
            room: room_label,
            notes,
            status,
            source: source.into(),
            edited,
            mark,
            conflict: conflict.map(|conflict| {
                let exams::ExamConflict { base, removed } = conflict;
                ExamConflict { base: base.into(), removed }
            }),
        }
    }
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct ExamSchedule {
    pub date: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) start_time: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) end_time: Option<String>,
    pub room: String,
}

impl From<exams::ExamSchedule> for ExamSchedule {
    fn from(schedule: exams::ExamSchedule) -> Self {
        let exams::ExamSchedule { date, start_time, end_time, room } = schedule;
        Self { date, start_time, end_time, room }
    }
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct ExamConflict {
    /// The published facts when the person last corrected the exam.
    pub base: ExamSchedule,
    /// The exam timetable no longer lists this exam.
    pub removed: bool,
}

/// The name a Core enum serializes as.
pub(super) fn wire_name<T: Serialize>(value: &T) -> String {
    match serde_json::to_value(value) {
        Ok(Value::String(name)) => name,
        _ => String::new(),
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct GpaSummary {
    pub scope: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) gpa: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) gpt: Option<f64>,
    pub(crate) earned_credits: f64,
}

impl From<&contracts::GpaSummary> for GpaSummary {
    fn from(summary: &contracts::GpaSummary) -> Self {
        Self {
            scope: summary.scope.clone(),
            gpa: summary.gpa,
            gpt: summary.gpt,
            earned_credits: summary.earned_credits,
        }
    }
}

/// One row of the 教務 GPA-by-term table, cell by cell.
#[derive(Clone, Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(default)]
pub(super) struct GpaTerm {
    pub cells: Value,
}

impl From<&school_records::GpaByTerm> for GpaTerm {
    fn from(row: &school_records::GpaByTerm) -> Self {
        Self { cells: json!(row.cells) }
    }
}

/// One cell of the 教務 graduation requirement tables.
#[derive(Clone, Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(default)]
pub(super) struct Requirement {
    pub(crate) table: u32,
    pub(crate) category: String,
    pub label: String,
    pub value: Value,
}

impl From<&school_records::RequirementProgress> for Requirement {
    fn from(cell: &school_records::RequirementProgress) -> Self {
        Self {
            table: cell.table,
            category: cell.category.clone(),
            label: cell.label.clone(),
            value: cell.value.as_str().into(),
        }
    }
}

/// One 教務 grade row; undergraduate and graduate pages fill different
/// fields.
#[derive(Clone, Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Grade {
    pub(crate) category: Text,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) instructor: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) recommended: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) credits: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) effective_credits: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quarter: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completed: Option<String>,
}

impl From<&school_records::Grade> for Grade {
    fn from(grade: &school_records::Grade) -> Self {
        Self {
            category: (&grade.category).into(),
            title: grade.title.clone(),
            code: grade.code.clone(),
            instructor: grade.instructor.clone(),
            recommended: grade.recommended.clone(),
            credits: grade.credits.clone(),
            effective_credits: grade.effective_credits,
            result: grade.result.clone(),
            quarter: grade.quarter.clone(),
            completed: grade.completed.clone(),
        }
    }
}

/// One 教務 registration or declared-credit row.
#[derive(Clone, Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Registration {
    pub(crate) offering_id: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) instructor: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub term_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) quarters: Option<Vec<u8>>,
    /// Quarter, weekday and periods as the page lists them.
    #[serde(skip_serializing_if = "Value::is_null")]
    pub schedule: Value,
    /// Requirement category and mark (required, recommended, elective).
    #[serde(skip_serializing_if = "Value::is_null")]
    pub requirement: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) course_state: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) declared_only: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) credits: Option<Credits>,
    #[serde(skip_serializing_if = "Value::is_null")]
    pub(crate) unit: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) unit_total: Option<f64>,
}

impl From<&school_records::Registration> for Registration {
    fn from(row: &school_records::Registration) -> Self {
        Self {
            offering_id: row.offering_id.clone(),
            title: row.title.clone().unwrap_or_default(),
            code: row.code.clone(),
            instructor: row.instructor.clone(),
            // Its page names the quarters alone.
            term_id: None,
            quarters: row.quarters.clone(),
            schedule: json!(row.schedule),
            requirement: json!(row.requirement),
            course_state: row.course_state.clone(),
            declared_only: row.declared_only,
            credits: row.credits.as_ref().map(Credits::from),
            unit: json!(row.unit),
            unit_total: row.unit_total,
        }
    }
}

/// A course offering in the local catalog.
#[derive(Clone, Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Offering {
    pub id: String,
    pub year: i32,
    pub(crate) quarters: Vec<String>,
    pub code: String,
    pub title: Text,
    pub(crate) instructors: Vec<Text>,
    pub(crate) instruction_language: String,
    pub(crate) credits: Credits,
    /// Weekly slots, intensive dates or registration-only rows.
    pub schedule: Value,
    pub(crate) intensive: bool,
    pub(crate) syllabus_url: String,
}

impl From<&contracts::Offering> for Offering {
    fn from(offering: &contracts::Offering) -> Self {
        let quarters = offering.quarters.iter();
        Self {
            id: offering.meta.id.clone(),
            year: offering.year,
            quarters: quarters
                .map(|quarter| quarter.as_str().to_owned())
                .collect(),
            code: offering.code.clone(),
            title: (&offering.title).into(),
            instructors: all(&offering.instructors),
            instruction_language: offering.instruction_language.as_str().to_owned(),
            credits: (&offering.credits).into(),
            schedule: json!(offering.schedule),
            intensive: offering.intensive,
            syllabus_url: offering.syllabus_url.clone(),
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct RecommendedCourse {
    pub(crate) admission_year: i32,
    pub(crate) department_id: String,
    pub(crate) category: Text,
    pub level: i32,
    pub code: String,
    pub group: String,
    /// required or recommended.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mark: Option<String>,
    pub title: Text,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) credits: Option<Credits>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

impl From<&contracts::RecommendedCourse> for RecommendedCourse {
    fn from(row: &contracts::RecommendedCourse) -> Self {
        let course = &row.course;
        Self {
            admission_year: row.admission_year,
            department_id: row.department_id.clone(),
            category: (&course.category).into(),
            level: course.level,
            code: course.code.clone(),
            group: course.group.clone(),
            mark: course.mark.clone(),
            title: (&course.title).into(),
            credits: course.credits.as_ref().map(Credits::from),
            note: course.note.clone(),
        }
    }
}
