//! A course's LMS content lesson by lesson, as every shell lays it out (the
//! desktop Lecture Desk, the mobile course page): each section's own text,
//! its files and links, the pages, labels and announcements shown inline, and
//! the lesson rail with its labels and where the course is.
use crate::error::RuleError;
use crate::schedule::lesson_plan::{
    class_at, class_day_span, course_classes, label_number, next_class_date, stored_marks,
    with_class_draft, ClassDayDraft, ClassDayEdit, ClassLesson, LessonAnchor, LessonRail,
    LessonSource, PlannedLesson, RailLesson,
};
use crate::schedule::school_reads::SchoolReads;
use crate::text::locale::ContentLanguage;
use crate::views::course_detail::{course_assignments, lms_record};
use crate::views::lms_html::{
    lesson_summary, mark_schedule, pictures_only, preferred_language, project_html, schedule_dates,
    unfilled_template, LmsTextVariants,
};
use crate::workspace::contracts::{Assignment, Course, Material, Workspace};
use crate::workspace::dates::tokyo_date;
use crate::workspace::rows::{self, Stored};
use chrono::{DateTime, FixedOffset};
use serde::{Deserialize, Serialize};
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

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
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

impl LessonItemKind {
    /// Whether its text shows in place, not on a page of its own.
    fn is_inline(self) -> bool {
        matches!(self, Self::Page | Self::Label | Self::Forum)
    }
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
    // Each series' titles, and where they stand among the sections.
    let mut series: Vec<Vec<(usize, &LessonTitle)>> = Vec::new();
    for (index, title) in titles.iter().enumerate() {
        let Some(title) = title else { continue };
        match series
            .iter_mut()
            .find(|members| members[0].1.series == title.series)
        {
            Some(members) => members.push((index, title)),
            None => series.push(vec![(index, title)]),
        }
    }
    let largest = series.iter().map(Vec::len).max();
    let main = series
        .iter()
        .position(|members| Some(members.len()) == largest);

    let mut labels = vec![None; titles.len()];
    for (rank, members) in series.iter().enumerate() {
        let own_count = Some(rank) == main;
        let counts = members
            .windows(2)
            .all(|pair| pair[0].1.number.checked_add(1) == Some(pair[1].1.number));
        for (order, (index, title)) in members.iter().enumerate() {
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

impl Material {
    /// The number of the section it is listed in.
    pub(crate) fn section(&self) -> i32 {
        self.section_number.unwrap_or(self.session)
    }

    /// The address an LMS item opens from, the same on every page that lists
    /// it: its activity page (`url`), else the file or link it resolved to
    /// (`resource_url`). `open_material` decides what either does; an empty
    /// value (a label has no page) is no address.
    pub(crate) fn source_url(&self) -> Option<&str> {
        let addresses = [self.url.as_deref(), self.resource_url.as_deref()];
        let mut addresses = addresses.into_iter().flatten();
        addresses.find(|address| !address.trim().is_empty())
    }

    /// The course's syllabus link among its materials, which the course page
    /// offers on its own rather than as course content.
    fn is_syllabus(&self) -> bool {
        let title = self.title.trim().to_lowercase();
        let links_there = |url: &String| url.starts_with("https://syllabus.s.isct.ac.jp/");
        title == "シラバス"
            || title == "syllabus"
            || self.resource_url.as_ref().is_some_and(links_there)
    }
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
pub(crate) struct CourseLayout<'a> {
    course: &'a Course,
    pub(crate) lessons: Vec<LessonContent>,
    pub(crate) material_reader_html: BTreeMap<String, LmsTextVariants>,
    pub(crate) other_assignment_ids: Vec<String>,
    /// Unsectioned assignments' details, indexed for the desktop outline
    /// (`CourseContent.search_text`); the sections are indexed once marked.
    search_text: BTreeMap<String, LmsTextVariants>,
    /// At least two sections are titled as lessons (第1回, 演習 2, …).
    lesson_course: bool,
}

pub(crate) fn course_layout<'a>(
    workspace: &'a Workspace,
    course_id: &str,
) -> Result<Option<CourseLayout<'a>>, RuleError> {
    let Some(course) = rows::by_id(&workspace.courses, course_id) else {
        return Ok(None);
    };
    let language = preferred_language(workspace);
    let materials: Vec<_> = workspace
        .materials
        .iter()
        .filter(|row| !row.is_deleted() && row.course_id == course_id)
        .filter(|row| row.visible != Some(false) && !row.is_syllabus())
        .collect();

    let mut layout = CourseLayout {
        course,
        lessons: listed_sections(workspace, course, language),
        material_reader_html: BTreeMap::new(),
        other_assignment_ids: Vec::new(),
        search_text: BTreeMap::new(),
        lesson_course: false,
    };
    for row in &materials {
        layout.add_material(row, language);
    }
    for assignment in course_assignments(workspace, course_id) {
        layout.add_assignment(assignment, &materials);
    }
    layout.lessons.sort_by_key(|lesson| lesson.section);
    // Lessons are numbered and labelled over every visible section, so a
    // lesson with nothing posted yet keeps its place in the count.
    layout.label_lessons();
    layout.lessons.retain(LessonContent::has_content);
    Ok(Some(layout))
}

/// Sections from the LMS record, which also carries each section's text;
/// a course without one keeps the sections its materials name.
fn listed_sections(
    workspace: &Workspace,
    course: &Course,
    language: Option<ContentLanguage>,
) -> Vec<LessonContent> {
    let record = lms_record(workspace, course);
    let sections = record.into_iter().flat_map(|record| &record.sections);
    let visible = sections.filter(|section| section.visible != Some(false));
    visible
        .map(|section| {
            let text = section.body_html.as_deref();
            let text = text.filter(|html| !unfilled_template(html));
            let html = text.map(|html| project_html(html, false, language));
            let html = html.unwrap_or_default();
            LessonContent {
                section: section.number.unwrap_or_default() as i32,
                section_id: section.id,
                title: section.title.clone(),
                summary: lesson_summary(&html.preferred),
                summary_html: html.preferred,
                original_summary_html: html.original,
                ..LessonContent::default()
            }
        })
        .collect()
}

impl LessonContent {
    fn has_content(&self) -> bool {
        self.number.is_some()
            || !self.summary_html.is_empty()
            || !self.items.is_empty()
            || !self.assignment_ids.is_empty()
    }
}

impl<'a> CourseLayout<'a> {
    /// The section a material row sits in: the one with its section id, else
    /// its section number; a section the LMS record lacks is added from the row.
    fn section_of(&mut self, row: &Material) -> &mut LessonContent {
        let section = row.section();
        let mut lessons = self.lessons.iter();
        let listed = lessons.position(|lesson| match (row.section_id, lesson.section_id) {
            (Some(row), Some(listed)) => row == listed,
            _ => lesson.section == section,
        });
        let index = listed.unwrap_or_else(|| {
            self.lessons.push(LessonContent {
                section,
                section_id: row.section_id,
                title: row.section_title.clone(),
                ..LessonContent::default()
            });
            self.lessons.len() - 1
        });
        &mut self.lessons[index]
    }

    fn add_material(&mut self, row: &Material, language: Option<ContentLanguage>) {
        let kind = kind_of(row.module.as_deref());
        let lesson = self.section_of(row);
        // Assignments and quizzes have pages of their own (AssignmentDetail).
        if matches!(row.module.as_deref(), Some("assign" | "quiz")) {
            return;
        }
        lesson.posted |= kind != LessonItemKind::Label;

        let id = &row.meta.id;
        let body = row.body_html.as_deref();
        let body = body.map(|html| project_html(html, true, language));
        let body = body.filter(|html| !html.preferred.is_empty());
        let (inline, reader) = if kind.is_inline() {
            (body, None)
        } else {
            (None, body)
        };
        let (body_html, original_body_html) = inline
            .map(|html| (Some(html.preferred), html.original))
            .unwrap_or_default();
        let posts = row.forum_posts.iter().flatten();
        let posts = posts.map(|post| CoursePost {
            id: post.id.clone(),
            title: post.title.clone(),
            source_url: post.source_url.clone(),
            posted_at: post.posted_at.clone(),
            body: project_html(&post.body_html, true, language),
        });
        lesson.items.push(LessonItem {
            posts: posts.collect(),
            material_id: id.clone(),
            kind,
            title: row.title.clone(),
            pictures_only: kind == LessonItemKind::Label
                && body_html.as_deref().is_some_and(pictures_only),
            body_html,
            original_body_html,
            source: row.source_url().map(str::to_owned),
        });
        if let Some(html) = reader {
            self.material_reader_html.insert(id.clone(), html);
        }
    }

    /// Each assignment sits where its LMS activity does.
    fn add_assignment(&mut self, assignment: &Assignment, materials: &[&Material]) {
        let id = assignment.meta.id.clone();
        let activity = assignment.lms_cmid.and_then(|cmid| {
            let mut rows = materials.iter();
            rows.find(|row| row.cmid == Some(cmid))
        });
        if let Some(row) = activity {
            self.section_of(row).assignment_ids.push(id);
            return;
        }
        #[cfg(feature = "desktop-workspaces")]
        index_text(&mut self.search_text, &id, &assignment.details, None);
        self.other_assignment_ids.push(id);
    }

    fn label_lessons(&mut self) {
        let lessons = self.lessons.iter();
        let titles: Vec<Option<LessonTitle>> = lessons
            .map(|lesson| lesson.title.as_deref().and_then(lesson_title))
            .collect();
        self.lesson_course = titles.iter().flatten().count() >= 2;
        let labels = if self.lesson_course {
            rail_labels(&titles)
        } else {
            vec![None; titles.len()]
        };
        for ((lesson, title), label) in self.lessons.iter_mut().zip(&titles).zip(labels) {
            let numbered = label.as_ref().and(title.as_ref());
            lesson.number = numbered.map(|title| title.number);
            if let Some(title) = numbered.filter(|_| lesson.summary.is_empty()) {
                lesson.summary.clone_from(&title.rest);
            }
            lesson.label = label.unwrap_or_else(|| {
                let title = lesson.title.as_deref().map(str::trim);
                let title = title.filter(|title| !title.is_empty());
                title.map_or_else(|| lesson.section.to_string(), str::to_owned)
            });
            lesson.label_number = label_number(&lesson.label);
        }
    }

    /// The lesson rail: numbered lessons in a lesson course, else every
    /// section.
    fn rail_lessons(&self) -> impl DoubleEndedIterator<Item = &LessonContent> {
        let lessons = self.lessons.iter();
        lessons.filter(|lesson| !self.lesson_course || lesson.number.is_some())
    }

    /// The rail and the dates the course's 授業計画 tables give its numbered
    /// lessons.
    fn rail(&self) -> LessonRail<'_> {
        let lessons = self.rail_lessons().map(|lesson| RailLesson {
            section_id: lesson.section_id,
            label: &lesson.label,
        });
        let texts = self.lessons.iter().flat_map(|lesson| {
            let items = lesson.items.iter();
            let bodies = items.filter_map(|item| item.body_html.as_ref());
            std::iter::once(&lesson.summary_html).chain(bodies)
        });
        let dates = texts
            .filter(|_| self.lesson_course)
            .flat_map(|html| schedule_dates(html));
        let plan = dates.filter_map(|dated| {
            // A bare-number rail label is the course's own series.
            let rail = self.rail_lessons().position(|lesson| {
                lesson.number == Some(dated.lesson)
                    && lesson.label.chars().all(|c| c.is_ascii_digit())
            })?;
            Some(PlannedLesson {
                rail,
                month: dated.month,
                day: dated.day,
            })
        });
        LessonRail {
            lessons: lessons.collect(),
            plan: plan.collect(),
            counts_from_start: self.lesson_course,
        }
    }

    /// Where the course is (`CourseContent::current_section`): `at` is the
    /// class a "this class" mark is recorded against.
    fn current_lesson(
        &self,
        classes: &[ClassLesson],
        at: Option<&ClassLesson>,
    ) -> Option<&LessonContent> {
        let lesson_of = |class: &ClassLesson| {
            let section = class.section_id?;
            let mut rail = self.rail_lessons();
            rail.find(|lesson| lesson.section_id == Some(section))
        };
        // A class the person set from today's page counts as begun.
        let marked = at.filter(|class| class.source == Some(LessonSource::Marked));
        let held = || {
            let mut held = classes.iter().rev().filter(|class| class.held);
            held.find_map(lesson_of)
        };
        let posted = || self.rail_lessons().rev().find(|lesson| lesson.posted);
        marked
            .and_then(lesson_of)
            .or_else(held)
            .or_else(posted)
            .or_else(|| self.rail_lessons().next())
    }

    /// Schedule tables are marked against the lesson the course is at.
    fn mark_schedules(&mut self, current: Option<u32>) {
        let mark = |html: &mut String| *html = mark_schedule(html, current);
        for lesson in &mut self.lessons {
            mark(&mut lesson.summary_html);
            lesson.original_summary_html.iter_mut().for_each(mark);
            for item in &mut lesson.items {
                item.body_html.iter_mut().for_each(mark);
                item.original_body_html.iter_mut().for_each(mark);
                for post in &mut item.posts {
                    mark(&mut post.body.preferred);
                    post.body.original.iter_mut().for_each(mark);
                }
            }
        }
    }

    #[cfg(feature = "desktop-workspaces")]
    fn index_sections(&mut self) {
        let index = &mut self.search_text;
        for lesson in &self.lessons {
            let section = format!("section:{}", lesson.section);
            let original = lesson.original_summary_html.as_deref();
            index_text(index, &section, &lesson.summary_html, original);
            for item in &lesson.items {
                if let Some(html) = &item.body_html {
                    index_text(index, &item.material_id, html, item.original_body_html.as_deref());
                }
                for post in &item.posts {
                    let original = post.body.original.as_deref();
                    index_text(index, &post.id, &post.body.preferred, original);
                }
            }
        }
    }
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
    workspace: &Workspace,
    school: &SchoolReads,
    course_id: &str,
    draft: &ClassDayDraft,
    edit: Option<&ClassDayEdit>,
    now: DateTime<FixedOffset>,
) -> Result<Option<ClassDaysView>, RuleError> {
    let Some(layout) = course_layout(workspace, course_id)? else {
        return Ok(None);
    };
    let span = class_day_span(workspace, course_id)?;
    let saved = course_classes(workspace, school, course_id)?;
    let draft = match edit {
        Some(edit) => {
            let drafted = with_class_draft(workspace, school, course_id, draft)?;
            let current = course_classes(&drafted, school, course_id)?;
            draft.clone().edited(edit, &current, &saved, span.as_ref())
        }
        None => draft.clone(),
    };
    let preview = with_class_draft(workspace, school, course_id, &draft)?;
    let class_times = course_classes(&preview, school, course_id)?;

    let rail = layout.rail();
    let mut classes = rail.align(&class_times, &stored_marks(layout.course), now);
    for class in &mut classes {
        let mut saved = saved.iter();
        let before = saved.find(|day| day.occurrence() == class.occurrence);
        class.edited = before.is_none_or(|day| day.status != class.status);
    }
    let held = classes.iter().filter(|class| class.takes_place).count() as u32;
    let lessons = layout.lesson_course.then_some(rail.lessons.len() as u32);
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

pub fn course_content(
    workspace: &Workspace,
    school: &SchoolReads,
    course_id: &str,
    now: DateTime<FixedOffset>,
) -> Result<Option<CourseContent>, RuleError> {
    let Some(mut layout) = course_layout(workspace, course_id)? else {
        return Ok(None);
    };
    // The class times only place lessons; content reads without them, so a
    // timetable Core cannot resolve leaves the page without classes.
    let class_times = course_classes(workspace, school, course_id).unwrap_or_default();
    let span = class_day_span(workspace, course_id).ok().flatten();
    let marks = stored_marks(layout.course);

    let classes = layout.rail().align(&class_times, &marks, now);
    let today = tokyo_date(now);
    let at = class_at(&classes, &today).map(|index| &classes[index]);
    let current = layout.current_lesson(&classes, at);
    let current_section = current.map(|lesson| lesson.section);
    let current_number = current.and_then(|lesson| lesson.number);
    layout.mark_schedules(current_number);
    #[cfg(feature = "desktop-workspaces")]
    layout.index_sections();

    Ok(Some(CourseContent {
        course_id: course_id.into(),
        lessons: layout.lessons,
        material_reader_html: layout.material_reader_html,
        search_text: layout.search_text,
        other_assignment_ids: layout.other_assignment_ids,
        current_section,
        class_at: at.map(|class| class.occurrence.clone()),
        class_at_today: at.is_some_and(|class| class.date == today),
        classes,
        marks,
        class_from: span.as_ref().map(|(from, _)| from.clone()),
        class_to: span.map(|(_, to)| to),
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
