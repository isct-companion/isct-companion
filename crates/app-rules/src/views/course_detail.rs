//! One course and one assignment as their pages show them.
use crate::files::names::folder_name;
use crate::schedule::class_room;
use crate::schedule::class_room::RoomConflict;
use crate::schedule::course_scope::course_terms;
use crate::schedule::exams::{exam_views, ExamView};
use crate::schedule::occurrence::covering_meetings;
use crate::schedule::school_reads::SchoolReads;
use crate::schedule::tasks::{
    assignment_state, deadline_view, hand_in_availability, AssignmentState, HandInAvailability,
    TaskDeadlineView,
};
#[cfg(not(feature = "demo"))]
use crate::school::syllabus::syllabus_offering;
use crate::text::locale::ContentLanguage;
use crate::views::lms_html::{preferred_language, project_html};
use crate::workspace::dates::parse_timestamp;
use crate::workspace::periods::teaching_periods;
use crate::workspace::records::{array, not_deleted as visible, text, visible_by_id};
use chrono::{DateTime, FixedOffset};
use serde::{Deserialize, Serialize};
use serde_json::Value;
#[cfg(feature = "ts")]
use ts_rs::TS;

/// IDs into the stored records, without copying cached school records.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct CourseDetail {
    /// The course's name as every shell shows it: the person's own name for
    /// it, else the content language's.
    pub title: String,
    pub code: Option<String>,
    pub meetings: Vec<CourseMeeting>,
    /// Each room of the person's the school has changed since.
    pub room_conflicts: Vec<RoomConflict>,
    /// Its distinct rooms: the meetings', then those of slots without a
    /// weekly time.
    pub rooms: Vec<CourseRoom>,
    pub material_ids: Vec<String>,
    pub sections: Vec<i32>,
    pub assignment_ids: Vec<String>,
    /// The course's exams and quizzes. The `CourseDetail` query leaves out
    /// those already over.
    pub exams: Vec<ExamView>,
    /// The exam timetable's exam-week rows that hold an ordinary class, also
    /// without those over in the query.
    pub exam_classes: Vec<ExamView>,
    /// The class format of the catalog offering the course names, when the
    /// catalog holds it.
    pub format: Option<crate::workspace::contracts::ClassFormat>,
    /// The course's T2SCHOLA page, from the course itself or its LMS record.
    pub lms_url: Option<String>,
    /// The course's LMS id, which the course page sends in its `Open` hint.
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub lms_course_id: Option<u64>,
    pub syllabus_url: Option<String>,
    /// The content language, which LMS text published in both languages is
    /// filtered to when the person asks for one language.
    #[cfg_attr(feature = "ts", ts(type = "\"ja\" | \"en\""))]
    pub content_language: String,
}

/// One weekly meeting of a course, as its page heads it.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct CourseMeeting {
    /// 1 = Monday … 7 = Sunday.
    pub days: Vec<u8>,
    /// The teaching periods it spans; none for a clock of its own.
    pub periods: Option<Vec<u8>>,
    pub start_time: String,
    pub end_time: String,
    pub room: String,
    /// As shown (`Occurrence::room_label`).
    #[serde(default)]
    pub room_label: String,
}

/// One of a course's rooms, as its page lists them under the times.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct CourseRoom {
    /// The school's own text, or the person's, which the map opens with.
    pub room: String,
    /// As shown (`Occurrence::room_label`).
    pub label: String,
    /// The line that says more than the times above it: the label with the
    /// building, the room's name and the school's own text, or the label
    /// alone of a room without a weekly time.
    pub line: Option<String>,
}

/// School and personal room text shared by the course page and lecture search.
pub fn course_rooms<'a>(
    school: &'a SchoolReads,
    course: &'a Value,
) -> impl Iterator<Item = (&'a str, bool)> {
    let timed = array(course, "meetings")
        .iter()
        .filter_map(|meeting| text(meeting, "room"))
        .map(|raw| (raw, true));
    let untimed = text(course, "offeringId")
        .and_then(|id| school.offering(id))
        .into_iter()
        .flat_map(|offering| &offering.untimed_rooms)
        .map(|raw| (raw.as_str(), false));
    timed.chain(untimed)
}

/// The distinct rooms of `course`, in order.
fn rooms(school: &SchoolReads, course: &Value) -> Vec<CourseRoom> {
    let mut rooms = Vec::<CourseRoom>::new();
    for (raw, timed) in course_rooms(school, course) {
        let room = if timed {
            school.rooms.of_course(course, raw)
        } else {
            school.rooms.printed(raw)
        };
        if room.label.is_empty() || rooms.iter().any(|known| known.label == room.label) {
            continue;
        }
        let line = match room.place {
            Some(place) => Some(format!("{} · {place}", room.label)),
            None => (!timed).then(|| room.label.clone()),
        };
        rooms.push(CourseRoom {
            room: room.raw,
            label: room.label,
            line,
        });
    }
    rooms
}

impl CourseDetail {
    /// The course page lists only exams and exam-week classes still to come.
    pub(crate) fn without_ended(mut self, now: DateTime<FixedOffset>) -> Self {
        self.exams.retain(|exam| !exam.ended(now));
        self.exam_classes.retain(|exam| !exam.ended(now));
        self
    }
}

fn lms_url(workspace: &Value, course: &Value) -> Option<String> {
    let provider = course.pointer("/source/provider").and_then(Value::as_str);
    if let Some(url) = text(course, "url").filter(|url| {
        provider == Some("lms")
            && url::Url::parse(url).is_ok_and(|url| crate::school::lms::is_lms_origin(&url))
    }) {
        return Some(url.into());
    }
    lms_record(workspace, course)
        .and_then(|row| text(row, "url"))
        .map(str::to_owned)
}

/// The course's LMS id: its LMS record's, or an LMS-sourced course's own.
fn lms_course_id(workspace: &Value, course: &Value) -> Option<u64> {
    lms_record(workspace, course)
        .and_then(|row| row.get("lmsId").and_then(Value::as_u64))
        .or_else(|| {
            let provider = course.pointer("/source/provider").and_then(Value::as_str);
            let external = course.pointer("/source/externalId").and_then(Value::as_str);
            external
                .filter(|_| provider == Some("lms"))
                .and_then(|id| id.parse().ok())
        })
}

/// The course's LMS record (school records' `lmsCourses`), by offering or by
/// the LMS id an LMS-only course carries.
pub(crate) fn lms_record<'a>(workspace: &'a Value, course: &Value) -> Option<&'a Value> {
    let provider = course.pointer("/source/provider").and_then(Value::as_str);
    let offering = text(course, "offeringId");
    let external = course.pointer("/source/externalId").and_then(Value::as_str);
    array(workspace, "lmsCourses").iter().find(|row| {
        (offering.is_some() && text(row, "offeringId") == offering)
            || (provider == Some("lms")
                && row
                    .get("lmsId")
                    .and_then(Value::as_i64)
                    .is_some_and(|id| Some(id.to_string().as_str()) == external))
    })
}

/// The course's シラバス page in the content language, from its offering or
/// a シラバス link the course or its materials carry.
#[cfg(not(feature = "demo"))]
fn syllabus_url(workspace: &Value, course: &Value, materials: &[&Value]) -> Option<String> {
    let linked = || {
        std::iter::once(text(course, "url"))
            .chain(materials.iter().map(|row| text(row, "resourceUrl")))
            .flatten()
            .find_map(syllabus_offering)
    };
    text(course, "offeringId")
        .map(str::to_owned)
        .or_else(linked)
        .map(|id| crate::school::syllabus::syllabus_url(&id, ContentLanguage::of(workspace).code()))
}

pub fn course_detail(workspace: &Value, school: &SchoolReads, course_id: &str) -> CourseDetail {
    let content_language = ContentLanguage::of(workspace).code().to_owned();
    let Some(course) = visible_by_id(workspace, "courses", course_id) else {
        return CourseDetail {
            content_language,
            ..CourseDetail::default()
        };
    };
    let mut materials: Vec<_> = array(workspace, "materials")
        .iter()
        .filter(|row| {
            visible(row)
                && text(row, "courseId") == Some(course_id)
                && row.get("visible").and_then(Value::as_bool) != Some(false)
                && !matches!(text(row, "module"), Some("assign" | "quiz"))
        })
        .collect();
    #[cfg(not(feature = "demo"))]
    let syllabus_url = syllabus_url(workspace, course, &materials);
    // The demo scene's offerings have no syllabus page.
    #[cfg(feature = "demo")]
    let syllabus_url = None;
    let lms_url = lms_url(workspace, course);
    let section = |row: &&Value| {
        row.get("sectionNumber")
            .and_then(Value::as_i64)
            .or_else(|| row.get("session").and_then(Value::as_i64))
            .unwrap_or_default() as i32
    };
    materials.sort_by_key(section);
    let mut sections: Vec<_> = materials.iter().map(section).collect();
    sections.dedup();
    let mut assignments: Vec<_> = array(workspace, "assignments")
        .iter()
        .filter(|row| {
            visible(row)
                && text(row, "courseId") == Some(course_id)
                && row.get("hidden").and_then(Value::as_bool) != Some(true)
        })
        .collect();
    assignments.sort_by_key(|row| text(row, "dueAt").unwrap_or("~"));
    let (exam_classes, exams) = course_terms(workspace, course)
        .iter()
        .flat_map(|term| exam_views(workspace, school, term))
        .filter(|exam| exam.course_id.as_deref() == Some(course_id))
        .partition(|exam| exam.kind == "class");
    let ids = |rows: Vec<&Value>| {
        rows.iter()
            .filter_map(|row| text(row, "id").map(str::to_owned))
            .collect()
    };
    // The same classes as the timetable's.
    let mut listed = course.clone();
    listed["meetings"] = covering_meetings(
        array(course, "meetings"),
        &teaching_periods(workspace).unwrap_or_default(),
    )
    .into();
    let meetings = array(&listed, "meetings");
    let mut room_conflicts = Vec::new();
    for meeting in meetings {
        if let Some(conflict) = class_room::conflict(course, meeting, &school.rooms) {
            if !room_conflicts.contains(&conflict) {
                room_conflicts.push(conflict);
            }
        }
    }
    CourseDetail {
        title: text(course, "title").unwrap_or_default().into(),
        code: text(course, "code")
            .filter(|code| !code.is_empty())
            .map(str::to_owned),
        meetings: meetings
            .iter()
            .filter_map(|meeting| serde_json::from_value(meeting.clone()).ok())
            .map(|meeting: CourseMeeting| CourseMeeting {
                room_label: school.rooms.of_course(course, &meeting.room).label,
                ..meeting
            })
            .collect(),
        room_conflicts,
        rooms: rooms(school, &listed),
        material_ids: ids(materials),
        sections,
        assignment_ids: ids(assignments),
        exams,
        exam_classes,
        format: text(course, "offeringId")
            .and_then(|id| school.offering(id))
            .map(|offering| offering.format.clone()),
        lms_url,
        content_language,
        lms_course_id: lms_course_id(workspace, course),
        syllabus_url,
    }
}

pub fn files_of(course: &Value) -> Option<CourseKey> {
    text(course, "termId").map(|term| CourseKey {
        term: folder_name(term),
        course: folder_name(
            text(course, "code")
                .filter(|code| !code.is_empty())
                .or_else(|| text(course, "id"))
                .unwrap_or_default(),
        ),
    })
}

/// One assignment as the course page shows it: state, the teacher's text and
/// the files it links, read from LMS without opening the LMS page.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct AssignmentDetail {
    pub assignment_id: String,
    pub course_id: String,
    /// The course's name as every shell shows it (`CourseDetail::title`).
    pub course_title: String,
    pub title: String,
    pub due_at: Option<String>,
    pub deadline: Option<TaskDeadlineView>,
    pub state: AssignmentState,
    pub hand_in_availability: HandInAvailability,
    /// Stored LMS statuses for the agent assignment read. Shells use state.
    pub submission: Option<String>,
    pub submission_status: Option<String>,
    pub grade: Option<String>,
    /// The LMS page, where the person reviews and submits.
    pub source_url: Option<String>,
    /// The description as LMS shows it, without Moodle's own date lines,
    /// which the page states already.
    pub body_html: String,
    pub original_body_html: Option<String>,
    /// Notes the assignment row carries besides the LMS text.
    pub details: String,
    pub attachments: Vec<AssignmentAttachment>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct AssignmentAttachment {
    pub name: String,
    pub url: String,
}

/// The rules the desktop assignment card applied in the shell
/// (`LmsWorkspace.tsx`): its text is the LMS module row with the same cmid.
pub fn assignment_detail(
    workspace: &Value,
    assignment_id: &str,
    now: DateTime<FixedOffset>,
) -> Option<AssignmentDetail> {
    let assignment = visible_by_id(workspace, "assignments", assignment_id)?;
    let course_id = text(assignment, "courseId").unwrap_or_default();
    let raw = assignment_source_html(workspace, assignment);
    let owned = |key: &str| text(assignment, key).map(str::to_owned);
    let state = assignment_state(assignment, now);
    let html = project_html(raw, true, preferred_language(workspace));
    Some(AssignmentDetail {
        assignment_id: assignment_id.into(),
        course_id: course_id.into(),
        course_title: visible_by_id(workspace, "courses", course_id)
            .and_then(|course| text(course, "title"))
            .unwrap_or_default()
            .into(),
        title: text(assignment, "title").unwrap_or_default().into(),
        due_at: owned("dueAt"),
        deadline: text(assignment, "dueAt")
            .and_then(|due| parse_timestamp(due).ok())
            .map(|due| deadline_view(due, now)),
        state,
        hand_in_availability: hand_in_availability(assignment, state),
        submission: owned("submission"),
        submission_status: owned("submissionStatus"),
        grade: owned("grade"),
        source_url: owned("sourceUrl"),
        attachments: attachments(raw),
        body_html: html.preferred,
        original_body_html: html.original,
        details: text(assignment, "details").unwrap_or_default().into(),
    })
}

/// The LMS text of an assignment: the module row with the same cmid.
pub(crate) fn assignment_source_html<'a>(workspace: &'a Value, assignment: &Value) -> &'a str {
    assignment
        .get("lmsCmid")
        .and_then(Value::as_u64)
        .and_then(|cmid| {
            array(workspace, "materials")
                .iter()
                .find(|row| visible(row) && row.get("cmid").and_then(Value::as_u64) == Some(cmid))
        })
        .and_then(|row| text(row, "bodyHtml"))
        .unwrap_or_default()
}

/// LMS files the description links (`pluginfile.php`), once each, named by
/// their file name.
fn attachments(html: &str) -> Vec<AssignmentAttachment> {
    let Ok(links) = scraper::Selector::parse(r#"a[href*="/pluginfile.php/"]"#) else {
        return Vec::new();
    };
    let page = scraper::Html::parse_fragment(html);
    let mut found: Vec<AssignmentAttachment> = Vec::new();
    for link in page.select(&links) {
        let Some(href) = link.value().attr("href") else {
            continue;
        };
        let Ok(url) = url::Url::parse(href) else {
            continue;
        };
        if !crate::school::lms::is_plugin_file_url(&url)
            || found.iter().any(|known| known.url == href)
        {
            continue;
        }
        let file = url
            .path_segments()
            .and_then(|mut segments| segments.next_back())
            .map(|segment| {
                percent_encoding::percent_decode_str(segment)
                    .decode_utf8_lossy()
                    .into_owned()
            })
            .filter(|name| !name.is_empty());
        let label = link.text().collect::<String>().trim().to_owned();
        found.push(AssignmentAttachment {
            name: file
                .or((!label.is_empty()).then_some(label))
                .unwrap_or_else(|| "attachment".into()),
            url: href.into(),
        });
    }
    found
}

// Course details retain cached rows until tombstoned; exam freshness is checked separately.

/// A course's download folder: `<term>/<course>` under the files directory.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct CourseKey {
    pub term: String,
    pub course: String,
}
