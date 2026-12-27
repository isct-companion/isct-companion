//! A course's LMS content lesson by lesson, as every shell lays it out (the
//! desktop Lecture Desk, the mobile course page): each section's own text,
//! its files and links, the pages, labels and announcements shown inline, and
//! the lesson rail with its labels and where the course is.
use crate::error::RuleError;
use crate::schedule::lesson_plan::{
    align, class_at, class_day_span, course_classes, label_number, next_class_date, stored_marks,
    with_class_draft, ClassDayDraft, ClassDayEdit, ClassLesson, LessonAnchor, LessonSource,
    RailLesson,
};
use crate::schedule::school_reads::SchoolReads;
use crate::views::course_detail::{course_assignments, lms_record};
use crate::views::lms_html::{
    lesson_summary, mark_schedule, pictures_only, preferred_language, project_html, schedule_dates,
    LmsTextVariants,
};
use crate::workspace::contracts::Course;
use crate::workspace::dates::tokyo_date;
use crate::workspace::records::{array, not_deleted as visible, text};
use crate::workspace::rows;
use chrono::{DateTime, FixedOffset};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
#[cfg(feature = "ts")]
use ts_rs::TS;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct CourseContent {
    pub course_id: String,
    /// Sections with anything in them, and every lesson of a course that
    /// numbers its lessons, in section order.
    pub lessons: Vec<LessonContent>,
    pub material_reader_html: BTreeMap<String, LmsTextVariants>,
    /// Plain text indexed by section, activity, post or unsectioned assignment for the desktop outline.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[cfg_attr(
        feature = "ts",
        ts(optional, as = "Option<BTreeMap<String, LmsTextVariants>>")
    )]
    pub search_text: BTreeMap<String, LmsTextVariants>,
    /// The course's assignments set outside any section (their LMS activity
    /// is not among the materials).
    pub other_assignment_ids: Vec<String>,
    /// Where the course is, as the lesson rail marks it: the lesson of the
    /// last class that has begun (`classes`), or of the class `class_at`
    /// names once the person set its lesson. When no class that has begun
    /// has a lesson, the last numbered lesson with material (teachers post
    /// around class); in a course without numbered lessons, the last section
    /// with any.
    pub current_section: Option<i32>,
    /// The class a "this class" mark is recorded against: the one in
    /// progress or held earlier today, else the next one. `None` when the
    /// course has no classes.
    pub class_at: Option<String>,
    /// `class_at` is today's class (in Japan), not the next one.
    #[serde(default)]
    pub class_at_today: bool,
    /// Every class of the course's quarters in order, with the lesson each
    /// is (slotledger `3eb157`): what the lesson dates list shows
    /// and edits.
    pub classes: Vec<ClassLesson>,
    /// The lessons the person set, as stored: what `SetLessonMarks` puts
    /// back to undo a change.
    pub marks: Vec<LessonAnchor>,
    /// The first and last day a class date can be added (`AddClassDate`):
    /// the course's quarters.
    pub class_from: Option<String>,
    pub class_to: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct LessonContent {
    /// The LMS section number (0 is the course's general section).
    pub section: i32,
    /// The LMS section id, which a lesson mark (`RecordLesson`) names.
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub section_id: Option<u64>,
    pub title: Option<String>,
    /// The lesson number read from the title (第3回, Lecture 3, #3), when the
    /// course numbers at least two of its sections. Set exactly on the
    /// lessons of the rail.
    pub number: Option<u32>,
    /// What the rail calls the section, shown as is (shells only truncate it
    /// to fit): a lesson of the course's main series by its number, one of
    /// another series by that series' own word and number (演習 3), a series
    /// whose numbers skip or repeat by its order; any other section by its
    /// own title.
    pub label: String,
    /// The label is a bare lesson number of the course's own count: shells
    /// word it in their language (第3回, Lesson 3) instead of showing it.
    pub label_number: Option<u32>,
    /// The section's own text (授業計画 and the like), made safe to render,
    /// with its lesson schedule tables marked against the current lesson:
    /// earlier rows `lmsRowPast`, its row `lmsRowNow`, cancelled rows
    /// `lmsRowOff`.
    pub summary_html: String,
    pub original_summary_html: Option<String>,
    /// The first line of that text without a short leading label
    /// (授業計画：, Course schedule:), which heads a folded lesson. A section
    /// without text has what its title says after the lesson number.
    pub summary: String,
    pub items: Vec<LessonItem>,
    /// The assignments set in this section, which have pages of their own
    /// (`AssignmentDetail`).
    pub assignment_ids: Vec<String>,
    /// Whether the section has material besides assignments and labels: a
    /// label alone ("posted after class") is not the lesson's material.
    pub posted: bool,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct LessonItem {
    pub material_id: String,
    pub kind: LessonItemKind,
    pub title: String,
    /// The text shown in place, for pages, labels and announcements, with
    /// schedule tables marked as in `LessonContent.summary_html`.
    pub body_html: Option<String>,
    pub original_body_html: Option<String>,
    /// A label of pictures without words: a shell with room lays a run of
    /// them side by side.
    pub pictures_only: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(optional, as = "Option<Vec<CoursePost>>"))]
    pub posts: Vec<CoursePost>,
    /// The LMS page or file Core resolves and downloads.
    pub source: Option<String>,
}

/// A discussion in a course outline. Only its teacher-written body is HTML.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct CoursePost {
    pub id: String,
    pub title: String,
    pub posted_at: Option<String>,
    pub source_url: String,
    pub body: LmsTextVariants,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub enum LessonItemKind {
    File,
    Link,
    Folder,
    /// A page: shown in place under its title.
    Page,
    /// A label: text the teacher put between items, shown in place.
    Label,
    /// Announcements and discussions, shown in place.
    Forum,
    /// Anything else LMS offers (quizzes' neighbours, tools): its page.
    Other,
}

/// A numbered section title: its lesson number and the series it counts.
pub(crate) struct LessonTitle {
    pub(crate) number: u32,
    /// The title up to its number with the number taken out, without
    /// whitespace or case: 第回, 演習第回, lecture. Lectures and recitations
    /// numbered side by side (第3回, 演習第3回) are two series, told apart
    /// by the teacher's own words rather than by a list of them.
    series: String,
    /// How the series names itself: the teacher's text before the number
    /// (演習 in 演習第3回), else the words around it (Week in Week 3). Empty
    /// for a bare number (01, 3.).
    name: String,
    /// What the title says after the number, on NFKC text: イントロダクション
    /// in 01. イントロダクション, 2026-12-04 in 01 (2026-12-04).
    rest: String,
}

/// `第3回`, `Lecture 3`, `Lesson 3Q-1`, and a title that starts with a bare
/// number (`#3.`, `03 (2026-12-11)`, `03 Trees`), on NFKC text so full-width
/// digits count. A date or an amount at the start (12/4, 2026年度) is none.
pub(crate) fn lesson_title(title: &str) -> Option<LessonTitle> {
    use unicode_normalization::UnicodeNormalization;
    static LESSON: std::sync::LazyLock<Result<regex::Regex, regex::Error>> =
        std::sync::LazyLock::new(|| {
            regex::Regex::new(concat!(
                r"(?i)第\s*(?<counted>[0-9]+)\s*[回講週]目?",
                r"|(?:lecture|lesson|class|week|session|day)\s*#?\s*(?:[1-4]Q\s*-\s*)?(?<named>[0-9]+)\b",
                r"|^\s*#?\s*(?<bare>[0-9]{1,2})",
                r"(?:\s*回目?|\s*[.:、)]|\s*$|\s*(?<open>[(\[【])|\s+(?<text>\p{L}|[-–—]\s))",
            ))
        });
    let normalized: String = title.nfkc().collect();
    let captures = LESSON.as_ref().ok()?.captures(&normalized)?;
    let whole = captures.get(0)?;
    let bare = captures.name("bare");
    let digits = captures
        .name("counted")
        .or_else(|| captures.name("named"))
        .or(bare)?;
    // The pattern reads one character into the text after a bare number.
    let end = captures
        .name("open")
        .or_else(|| captures.name("text"))
        .map_or(whole.end(), |next| next.start());
    let prefix = normalized.get(..whole.start())?.trim();
    let around = match bare {
        Some(_) => String::new(),
        None => format!(
            "{}{}",
            normalized.get(whole.start()..digits.start())?,
            normalized.get(digits.end()..end)?
        ),
    };
    let name = match prefix {
        "" => around.trim(),
        prefix => prefix,
    };
    Some(LessonTitle {
        number: digits.as_str().parse().ok()?,
        series: format!("{prefix}{around}")
            .chars()
            .filter(|c| !c.is_whitespace())
            .flat_map(char::to_lowercase)
            .collect(),
        name: name.to_owned(),
        rest: title_rest(normalized.get(end..)?).to_owned(),
    })
}

/// The words of a title after its lesson number, without the punctuation
/// that joins them to it or the one pair of brackets around all of them.
fn title_rest(after: &str) -> &str {
    let rest = after
        .trim_start_matches(|c: char| c.is_whitespace() || ".:、-–—".contains(c))
        .trim_end();
    rest.strip_prefix('(')
        .and_then(|inner| inner.strip_suffix(')'))
        .filter(|inner| !inner.contains(['(', ')']))
        .map_or(rest, str::trim)
}

/// The rail's labels, section by section (`None` off the rail). The series
/// with the most lessons (the first to appear on a tie) is the course's own
/// count and shows bare numbers; any other shows its name and number as the
/// teacher wrote them (演習 3), never translated. Bare numbers beside the
/// course's own count (1. 資料 among 第1回, 第2回) have no name to tell them
/// apart, so they are no lessons. A series whose numbers do not count up by
/// one (7, 9, 8, 11, 11) is numbered by its order instead.
fn rail_labels(titles: &[Option<LessonTitle>]) -> Vec<Option<String>> {
    let mut series: Vec<(&str, Vec<&LessonTitle>, Vec<usize>)> = Vec::new();
    for (index, title) in titles.iter().enumerate() {
        let Some(title) = title else { continue };
        match series.iter_mut().find(|(key, ..)| *key == title.series) {
            Some((_, members, indices)) => {
                members.push(title);
                indices.push(index);
            }
            None => series.push((title.series.as_str(), vec![title], vec![index])),
        }
    }
    let largest = series.iter().map(|(_, members, _)| members.len()).max();
    let main = series
        .iter()
        .position(|(_, members, _)| Some(members.len()) == largest);
    let mut labels = vec![None; titles.len()];
    for (rank, (_, members, indices)) in series.iter().enumerate() {
        let own_count = Some(rank) == main;
        let counts = members
            .windows(2)
            .all(|pair| pair[0].number.checked_add(1) == Some(pair[1].number));
        for (order, (title, index)) in members.iter().zip(indices).enumerate() {
            let number = if counts {
                title.number
            } else {
                u32::try_from(order + 1).unwrap_or(u32::MAX)
            };
            labels[*index] = match title.name.as_str() {
                _ if own_count => Some(number.to_string()),
                "" => None,
                name => Some(format!("{name} {number}")),
            };
        }
    }
    labels
}

fn section_of(row: &Value) -> i32 {
    row.get("sectionNumber")
        .and_then(Value::as_i64)
        .or_else(|| row.get("session").and_then(Value::as_i64))
        .unwrap_or_default() as i32
}

/// The address an LMS item opens from, the same on every page that lists it:
/// its activity page (`url`), else the file or link it resolved to
/// (`resourceUrl`). `open_material` decides what either does; an empty
/// value (a label has no page) is no address.
pub(crate) fn item_source(row: &Value) -> Option<&str> {
    let address = |key| text(row, key).filter(|value| !value.trim().is_empty());
    address("url").or_else(|| address("resourceUrl"))
}

/// The course's syllabus link among its materials, which the course page
/// offers on its own rather than as course content.
fn syllabus(row: &Value) -> bool {
    let title = text(row, "title").unwrap_or_default().trim().to_lowercase();
    title == "シラバス"
        || title == "syllabus"
        || text(row, "resourceUrl")
            .is_some_and(|url| url.starts_with("https://syllabus.s.isct.ac.jp/"))
}

/// The section a material row sits in: the one with its section id, else
/// its section number; a section the LMS record lacks is added from the row.
fn place(lessons: &mut Vec<(Option<u64>, LessonContent)>, row: &Value) -> usize {
    let section = section_of(row);
    let section_id = row.get("sectionId").and_then(Value::as_u64);
    if let Some(index) = lessons
        .iter()
        .position(|(id, lesson)| match (section_id, id) {
            (Some(section_id), Some(id)) => section_id == *id,
            _ => lesson.section == section,
        })
    {
        return index;
    }
    lessons.push((
        section_id,
        LessonContent {
            section,
            section_id,
            title: text(row, "sectionTitle").map(str::to_owned),
            number: None,
            label: String::new(),
            label_number: None,
            summary_html: String::new(),
            original_summary_html: None,
            summary: String::new(),
            items: Vec::new(),
            assignment_ids: Vec::new(),
            posted: false,
        },
    ));
    lessons.len() - 1
}

pub(crate) fn kind_of(module: Option<&str>) -> LessonItemKind {
    match module {
        Some("resource") => LessonItemKind::File,
        Some("url") => LessonItemKind::Link,
        Some("folder") => LessonItemKind::Folder,
        Some("page") => LessonItemKind::Page,
        Some("label") => LessonItemKind::Label,
        Some("forum") => LessonItemKind::Forum,
        None => LessonItemKind::File,
        Some(_) => LessonItemKind::Other,
    }
}

/// A course's sections with their items and assignments placed, labelled
/// and numbered: what every reading of the content starts from, before the
/// lesson the course is at gets marked.
pub(crate) struct CourseLayout {
    course: Course,
    pub(crate) lessons: Vec<LessonContent>,
    pub(crate) material_reader_html: BTreeMap<String, LmsTextVariants>,
    pub(crate) other_assignment_ids: Vec<String>,
    /// Unsectioned assignments' details, indexed for the desktop outline
    /// (`CourseContent.search_text`); the sections are indexed once marked.
    search_text: BTreeMap<String, LmsTextVariants>,
    /// At least two sections are titled as lessons (第1回, 演習 2, …).
    lesson_course: bool,
}

pub(crate) fn course_layout(
    workspace: &Value,
    course_id: &str,
) -> Result<Option<CourseLayout>, RuleError> {
    let Some(course) = rows::shown::<Course>(workspace, course_id) else {
        return Ok(None);
    };
    let rows: Vec<&Value> = array(workspace, "materials")
        .iter()
        .filter(|row| {
            visible(row)
                && text(row, "courseId") == Some(course_id)
                && row.get("visible").and_then(Value::as_bool) != Some(false)
                && !syllabus(row)
        })
        .collect();
    let language = preferred_language(workspace);
    let mut material_reader_html = BTreeMap::new();
    // Sections from the LMS record, which also carries each section's text;
    // a course without one keeps the sections its materials name.
    let mut lessons: Vec<(Option<u64>, LessonContent)> = Vec::new();
    for section in lms_record(workspace, &course)
        .and_then(|record| record.get("sections"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|section| section.get("visible").and_then(Value::as_bool) != Some(false))
    {
        let number = section
            .get("number")
            .and_then(|value| value.as_i64().or_else(|| value.as_str()?.parse().ok()))
            .unwrap_or_default() as i32;
        let id = section
            .get("id")
            .and_then(|value| value.as_u64().or_else(|| value.as_str()?.parse().ok()));
        let html = text(section, "bodyHtml")
            .map(|html| project_html(html, false, language))
            .unwrap_or_default();
        lessons.push((
            id,
            LessonContent {
                section: number,
                section_id: id,
                title: text(section, "title").map(str::to_owned),
                number: None,
                label: String::new(),
                label_number: None,
                summary: lesson_summary(&html.preferred),
                summary_html: html.preferred,
                original_summary_html: html.original,
                items: Vec::new(),
                assignment_ids: Vec::new(),
                posted: false,
            },
        ));
    }
    for row in &rows {
        let index = place(&mut lessons, row);
        let lesson = &mut lessons[index].1;
        let module = text(row, "module");
        // Assignments and quizzes have pages of their own (AssignmentDetail).
        if matches!(module, Some("assign" | "quiz")) {
            continue;
        }
        let kind = kind_of(module);
        lesson.posted |= kind != LessonItemKind::Label;
        let inline = matches!(
            kind,
            LessonItemKind::Page | LessonItemKind::Label | LessonItemKind::Forum
        );
        let body = text(row, "bodyHtml");
        let id = text(row, "id").unwrap_or_default();
        let html = body
            .map(|html| project_html(html, true, language))
            .filter(|html| !html.preferred.is_empty());
        let inline_html = if inline {
            html
        } else {
            if let Some(html) = html {
                material_reader_html.insert(id.to_owned(), html);
            }
            None
        };
        let (body_html, original_body_html) = inline_html
            .map(|html| (Some(html.preferred), html.original))
            .unwrap_or_default();
        let mut posts = Vec::new();
        if let Some(value) = row.get("forumPosts") {
            let records = Vec::<crate::school::lms::ForumPost>::deserialize(value)
                .map_err(|e| RuleError::InvalidInput(format!("forum posts in {id}: {e}")))?;
            posts.extend(records.into_iter().map(|post| CoursePost {
                id: post.id,
                title: post.title,
                source_url: post.source_url,
                posted_at: post.posted_at,
                body: project_html(&post.body_html, true, language),
            }));
        }
        lesson.items.push(LessonItem {
            posts,
            material_id: id.into(),
            kind,
            title: text(row, "title").unwrap_or_default().into(),
            pictures_only: kind == LessonItemKind::Label
                && body_html.as_deref().is_some_and(pictures_only),
            body_html,
            original_body_html,
            source: item_source(row).map(str::to_owned),
        });
    }
    // Each assignment sits where its LMS activity does.
    let mut other_assignment_ids = Vec::new();
    #[cfg_attr(not(feature = "desktop-workspaces"), allow(unused_mut))]
    let mut search_text = BTreeMap::new();
    for assignment in course_assignments(workspace, course_id) {
        let id = assignment.meta.id;
        let source = assignment.lms_cmid.and_then(|cmid| {
            rows.iter()
                .find(|row| row.get("cmid").and_then(Value::as_u64) == Some(cmid))
        });
        match source {
            Some(row) => {
                let index = place(&mut lessons, row);
                lessons[index].1.assignment_ids.push(id);
            }
            None => {
                #[cfg(feature = "desktop-workspaces")]
                index_text(&mut search_text, &id, &assignment.details, None);
                other_assignment_ids.push(id);
            }
        }
    }
    let mut lessons: Vec<LessonContent> = lessons.into_iter().map(|(_, lesson)| lesson).collect();
    lessons.sort_by_key(|lesson| lesson.section);
    // Lessons are numbered and labelled over every visible section, so a
    // lesson with nothing posted yet keeps its place in the count.
    let titles: Vec<Option<LessonTitle>> = lessons
        .iter()
        .map(|lesson| lesson.title.as_deref().and_then(lesson_title))
        .collect();
    let lesson_course = titles.iter().flatten().count() >= 2;
    let labels = if lesson_course {
        rail_labels(&titles)
    } else {
        vec![None; titles.len()]
    };
    for ((lesson, title), label) in lessons.iter_mut().zip(&titles).zip(labels) {
        let numbered = label.as_ref().and(title.as_ref());
        lesson.number = numbered.map(|title| title.number);
        if let Some(title) = numbered.filter(|_| lesson.summary.is_empty()) {
            lesson.summary.clone_from(&title.rest);
        }
        lesson.label = label.unwrap_or_else(|| {
            lesson
                .title
                .as_deref()
                .map(str::trim)
                .filter(|title| !title.is_empty())
                .map_or_else(|| lesson.section.to_string(), str::to_owned)
        });
        lesson.label_number = label_number(&lesson.label);
    }
    lessons.retain(|lesson| {
        lesson.number.is_some()
            || !lesson.summary_html.is_empty()
            || !lesson.items.is_empty()
            || !lesson.assignment_ids.is_empty()
    });
    Ok(Some(CourseLayout {
        course,
        lessons,
        material_reader_html,
        other_assignment_ids,
        search_text,
        lesson_course,
    }))
}

/// The class-days editor's view (slotledger `3eb157`): the course's class
/// days as they would be with the draft saved, numbered.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct ClassDaysView {
    /// The draft this view shows, once the query's edit is made: what the
    /// editor keeps and saves.
    pub draft: ClassDayDraft,
    pub classes: Vec<ClassLesson>,
    /// Quick add's day: the next day the course meets after its last class
    /// day, inside its quarters; none past the last one.
    pub quick_add: Option<String>,
    /// Where Add can pick a day: the course's quarters.
    pub class_from: Option<String>,
    pub class_to: Option<String>,
    /// How many lessons the course numbers, in a course that numbers them.
    pub lessons: Option<u32>,
    /// How many class days take place.
    pub held: u32,
    /// More class days take place than the course has lessons.
    pub too_many: bool,
    /// Dates that have a class already: Add cannot pick them.
    pub taken_dates: Vec<String>,
    /// The draft changes something: there is anything to save.
    pub unsaved: bool,
}

/// The class days `draft` would leave, numbered, without writing anything:
/// what the editor shows while the person changes days before saving.
pub fn class_days(
    workspace: &Value,
    school: &SchoolReads,
    course_id: &str,
    draft: &ClassDayDraft,
    edit: Option<&ClassDayEdit>,
    now: DateTime<FixedOffset>,
) -> Result<Option<ClassDaysView>, RuleError> {
    let Some(CourseLayout {
        course,
        lessons,
        lesson_course,
        ..
    }) = course_layout(workspace, course_id)?
    else {
        return Ok(None);
    };
    let span = class_day_span(workspace, course_id)?;
    let saved = course_classes(workspace, school, course_id)?;
    let draft = match edit {
        Some(edit) => {
            let current = course_classes(
                &with_class_draft(workspace, school, course_id, draft)?,
                school,
                course_id,
            )?;
            draft.clone().edited(edit, &current, &saved, span.as_ref())
        }
        None => draft.clone(),
    };
    let preview = with_class_draft(workspace, school, course_id, &draft)?;
    let (rail, plan) = rail_and_plan(&lessons, lesson_course);
    let mut classes = align(
        &course_classes(&preview, school, course_id)?,
        &rail,
        &stored_marks(&course),
        &plan,
        lesson_course,
        now,
    );
    for class in &mut classes {
        class.edited = saved
            .iter()
            .find(|day| day.occurrence() == class.occurrence)
            .is_none_or(|day| day.status != class.status);
    }
    let held = classes.iter().filter(|class| class.takes_place).count() as u32;
    let lessons = lesson_course.then_some(rail.len() as u32);
    Ok(Some(ClassDaysView {
        quick_add: next_class_date(&preview, course_id, &classes, span.as_ref()),
        held,
        too_many: lessons.is_some_and(|lessons| held > lessons),
        lessons,
        taken_dates: classes.iter().map(|class| class.date.clone()).collect(),
        unsaved: draft != ClassDayDraft::default(),
        class_from: span.as_ref().map(|(from, _)| from.clone()),
        class_to: span.map(|(_, to)| to),
        draft,
        classes,
    }))
}

/// The lesson rail (numbered lessons in a lesson course, else every
/// section) and the dates the course's 授業計画 tables give its numbered
/// lessons (rail index, month, day).
fn rail_and_plan(
    lessons: &[LessonContent],
    lesson_course: bool,
) -> (Vec<RailLesson<'_>>, Vec<(usize, u32, u32)>) {
    let rail: Vec<&LessonContent> = lessons
        .iter()
        .filter(|lesson| !lesson_course || lesson.number.is_some())
        .collect();
    let plan = if lesson_course {
        lessons
            .iter()
            .flat_map(|lesson| {
                std::iter::once(&lesson.summary_html).chain(
                    lesson
                        .items
                        .iter()
                        .filter_map(|item| item.body_html.as_ref()),
                )
            })
            .flat_map(|html| schedule_dates(html))
            .filter_map(|(number, month, day)| {
                // A bare-number rail label is the course's own series.
                let index = rail.iter().position(|lesson| {
                    lesson.number == Some(number)
                        && lesson.label.chars().all(|c| c.is_ascii_digit())
                })?;
                Some((index, month, day))
            })
            .collect()
    } else {
        Vec::new()
    };
    let rail = rail
        .into_iter()
        .map(|lesson| RailLesson {
            section_id: lesson.section_id,
            label: &lesson.label,
        })
        .collect();
    (rail, plan)
}

pub fn course_content(
    workspace: &Value,
    school: &SchoolReads,
    course_id: &str,
    now: DateTime<FixedOffset>,
) -> Result<Option<CourseContent>, RuleError> {
    let Some(CourseLayout {
        course,
        mut lessons,
        material_reader_html,
        other_assignment_ids,
        #[cfg_attr(not(feature = "desktop-workspaces"), allow(unused_mut))]
        mut search_text,
        lesson_course,
    }) = course_layout(workspace, course_id)?
    else {
        return Ok(None);
    };
    // The rail: numbered lessons in a lesson course, else every section.
    let rail: Vec<&LessonContent> = lessons
        .iter()
        .filter(|lesson| !lesson_course || lesson.number.is_some())
        .collect();
    let (rail_lessons, plan) = rail_and_plan(&lessons, lesson_course);
    let marks = stored_marks(&course);
    // The class times only place lessons; content reads without them, so a
    // timetable Core cannot resolve leaves the page without classes.
    let class_times = course_classes(workspace, school, course_id).unwrap_or_default();
    let span = class_day_span(workspace, course_id).ok().flatten();
    let classes = align(
        &class_times,
        &rail_lessons,
        &marks,
        &plan,
        lesson_course,
        now,
    );
    let at = class_at(&classes, &tokyo_date(now));
    let section_of = |class: &ClassLesson| {
        rail.iter()
            .find(|lesson| class.section_id.is_some() && lesson.section_id == class.section_id)
            .copied()
    };
    // A class the person set from today's page counts as begun.
    let marked = at
        .map(|index| &classes[index])
        .filter(|class| class.source == Some(LessonSource::Marked))
        .and_then(section_of)
        .or_else(|| {
            classes
                .iter()
                .rev()
                .filter(|class| class.held)
                .find_map(section_of)
        });
    let current = marked.or_else(|| {
        if lesson_course {
            rail.iter()
                .rev()
                .find(|lesson| lesson.posted)
                .or(rail.first())
                .copied()
        } else {
            lessons
                .iter()
                .rev()
                .find(|lesson| lesson.posted)
                .or(lessons.first())
        }
    });
    let current_section = current.map(|lesson| lesson.section);
    // Schedule tables are marked against the lesson the course is at.
    let current_number = current.and_then(|lesson| lesson.number);
    for lesson in &mut lessons {
        lesson.summary_html = mark_schedule(&lesson.summary_html, current_number);
        if let Some(html) = &mut lesson.original_summary_html {
            *html = mark_schedule(html, current_number);
        }
        for item in &mut lesson.items {
            for post in &mut item.posts {
                post.body.preferred = mark_schedule(&post.body.preferred, current_number);
                if let Some(html) = &mut post.body.original {
                    *html = mark_schedule(html, current_number);
                }
            }
            for html in [&mut item.body_html, &mut item.original_body_html]
                .into_iter()
                .flatten()
            {
                *html = mark_schedule(html, current_number);
            }
        }
    }
    #[cfg(feature = "desktop-workspaces")]
    for lesson in &lessons {
        index_text(
            &mut search_text,
            &format!("section:{}", lesson.section),
            &lesson.summary_html,
            lesson.original_summary_html.as_deref(),
        );
        for item in &lesson.items {
            if let Some(html) = &item.body_html {
                index_text(
                    &mut search_text,
                    &item.material_id,
                    html,
                    item.original_body_html.as_deref(),
                );
            }
            for post in &item.posts {
                index_text(
                    &mut search_text,
                    &post.id,
                    &post.body.preferred,
                    post.body.original.as_deref(),
                );
            }
        }
    }
    Ok(Some(CourseContent {
        search_text,
        course_id: course_id.into(),
        current_section,
        class_at: at.map(|index| classes[index].occurrence.clone()),
        class_at_today: at.is_some_and(|index| classes[index].date == tokyo_date(now)),
        classes,
        marks,
        class_from: span.as_ref().map(|(from, _)| from.clone()),
        class_to: span.map(|(_, to)| to),
        lessons,
        material_reader_html,
        other_assignment_ids,
    }))
}

#[cfg(feature = "desktop-workspaces")]
fn index_text(
    index: &mut BTreeMap<String, LmsTextVariants>,
    id: &str,
    html: &str,
    original: Option<&str>,
) {
    if !html.is_empty() || original.is_some() {
        let words = |s: &str| {
            crate::text::html::plain_text(s)
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        };
        index.insert(
            id.to_owned(),
            LmsTextVariants {
                preferred: words(html),
                original: original.map(words),
            },
        );
    }
}
