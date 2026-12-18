//! Course reviews as shells see and ask for them. Labels come from the
//! shared catalogs: a tag `t` is `courseReviews.tag.<t>`, a row `r` is
//! `courseReviews.row.<r>`.
use serde::{Deserialize, Serialize};
#[cfg(feature = "ts")]
use ts_rs::TS;

/// Where a count comes from. Earlier years' tags and the app's own reviews
/// are never added together: one person may be in both.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub enum ReviewSource {
    /// Tags from earlier years' reviews, 2022 and later.
    Past,
    /// The same for 2021 and before, shown apart: many exams were online.
    PastEarly,
    App,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct YearCount {
    pub year: Option<u16>,
    pub count: u32,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct TagCount {
    pub tag: String,
    pub count: u32,
    /// Who said it, by year; a tap shows them.
    pub years: Vec<YearCount>,
}

/// One question of the form, as a line of the course page. Opposite answers
/// stand side by side; nothing is concluded for the reader.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct TagRow {
    pub row: String,
    pub tags: Vec<TagCount>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct SourceBlock {
    pub source: ReviewSource,
    /// At least this many people; earlier years count the largest tag.
    pub people: u32,
    pub first_year: Option<u16>,
    pub last_year: Option<u16>,
    pub rows: Vec<TagRow>,
    /// Some views were mentioned by fewer than two people and are not shown.
    pub views_held_back: bool,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub enum TeacherGroup {
    /// A teacher of the class the page was opened from.
    ThisClass,
    /// The same subject under other teachers; folded at first.
    OtherTeachers,
    /// No class to compare with: everything, filterable by teacher.
    All,
    /// Reviews that name no teacher.
    NoTeacher,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct TeacherBlock {
    pub group: TeacherGroup,
    pub teachers: Vec<String>,
    pub sources: Vec<SourceBlock>,
}

/// Self-reported grades in the seven bands 0–59, 60–69, 70–79, 80–84,
/// 85–89, 90–94, 95–100.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct GradeBands {
    pub counts: Vec<u32>,
    /// Each band's range as it is printed under its bar.
    pub labels: Vec<String>,
    pub total: u32,
    /// Fewer than five answered: say it may not be accurate.
    pub few: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct SubjectReviews {
    pub subject: String,
    pub title: String,
    pub codes: Vec<String>,
    /// The class's teachers when opened from a course.
    pub class_teachers: Vec<String>,
    /// Every teacher anyone named, for the filter.
    pub teachers: Vec<String>,
    pub blocks: Vec<TeacherBlock>,
    pub grades: Option<GradeBands>,
    /// Reviews with a text; reading them counts against the day's reads.
    pub texts: u32,
    /// The texts were read today and are kept on this device.
    pub texts_read: bool,
    /// Subjects whose texts can be read in one day.
    pub read_limit: u32,
    /// The review file is this day's; older when offline.
    pub file_day: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct ReviewText {
    pub id: String,
    pub lang: String,
    pub body: String,
    /// Machine translations by language; shells label them so.
    pub translations: std::collections::BTreeMap<String, String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct ReviewTexts {
    pub texts: Vec<ReviewText>,
    /// Subjects whose texts can still be read today.
    pub reads_left: Option<u32>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub enum BrowseSort {
    Reviews,
    Code,
}

/// The tags a list can be filtered by. A subject passes when it is the
/// answer most people gave on that question.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub enum BrowseTag {
    NoExam,
    NoAttendance,
    LightWork,
    OpenBook,
    LikePastPapers,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct BrowseFilter {
    /// Words separated by spaces; each must match the name, a code or a
    /// teacher.
    #[serde(default)]
    pub query: String,
    /// A department id of the finder's table.
    #[serde(default)]
    pub department: Option<String>,
    #[serde(default)]
    pub offered_this_year: bool,
    #[serde(default)]
    pub quarter: Option<u8>,
    #[serde(default)]
    pub reviewed: bool,
    #[serde(default)]
    pub tags: Vec<BrowseTag>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct BrowseRow {
    pub subject: String,
    pub title: String,
    pub codes: Vec<String>,
    pub teachers: Vec<String>,
    pub people: u32,
    /// Up to three facts most people agree on.
    pub tags: Vec<String>,
    pub quarters: Vec<u8>,
    /// Taken this quarter; listed first when nothing is typed.
    pub current: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct BrowsePage {
    pub rows: Vec<BrowseRow>,
    pub total: u32,
    /// A tag filter is on: only subjects with reviews can match.
    pub reviewed_only: bool,
}

/// One question of the form.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct FormRow {
    pub row: String,
    pub tags: Vec<String>,
    /// One answer, or any number.
    pub single: bool,
    /// Folded under "more".
    pub more: bool,
    /// Hidden once the exam answer is "no exam".
    pub exam: bool,
}

/// What the author sends for one subject. Nothing is required, but one of
/// tags, a score or a text.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct ReviewDraft {
    pub subject: String,
    #[serde(default)]
    pub tags: Vec<String>,
    /// Tags the model added that the author took back.
    #[serde(default)]
    pub ai_dropped: Vec<String>,
    #[serde(default)]
    pub year: Option<u16>,
    /// Japanese names as the catalog lists them; none for "not stated".
    #[serde(default)]
    pub teachers: Option<Vec<String>>,
    #[serde(default)]
    pub score: Option<u8>,
    #[serde(default)]
    pub text: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct ReviewForm {
    pub subject: String,
    pub title: String,
    pub rows: Vec<FormRow>,
    /// Filled from the course, or from the author's earlier review.
    pub draft: ReviewDraft,
    /// The teachers that may be named: the class's, or the subject's.
    pub teacher_choices: Vec<String>,
    /// Classes differ in teachers, so naming one narrows to one class.
    pub teachers_narrow: bool,
    pub text_limit: u32,
    /// The terms must be accepted before a first text is sent.
    pub terms_accepted: bool,
    /// The author already reviewed this subject, sent or not: the form edits
    /// it and can delete it.
    pub existing: bool,
    /// The tag that, when chosen, hides the rows marked `exam`.
    pub hides_exam: String,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub enum TextState {
    None,
    /// Waiting for a person to read it.
    Pending,
    /// Approved; public within three days.
    Waiting,
    Public,
    /// Sent back with `reason`; only its author sees it.
    Returned,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct MyReview {
    pub draft: ReviewDraft,
    pub title: String,
    /// Tags the model added from the text, which the author may take back.
    pub ai_tags: Vec<String>,
    /// Still on this device: not yet sent.
    pub unsent: bool,
    /// Sent; the tags and grade are public within three days.
    pub waiting: bool,
    pub text_state: TextState,
    /// A fixed reason code when sent back.
    pub reason: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct MyReviews {
    pub reviews: Vec<MyReview>,
    /// Suspended until this day, or "forever".
    pub suspended_until: Option<String>,
    /// A moderator's warning, as a reason code.
    pub warning: Option<String>,
    /// The server could not be reached; what is shown is this device's.
    pub offline: bool,
}

/// A course the person took, for "review my courses".
#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct TakenCourse {
    pub term: String,
    pub course_id: String,
    pub subject: Option<String>,
    pub title: String,
    pub teachers: Vec<String>,
    pub year: Option<u16>,
    pub reviewed: bool,
    /// What a quick answer on this row starts from: the subject, year and
    /// teachers, as the full form would fill them.
    pub draft: ReviewDraft,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "kebab-case")]
pub enum ReportReason {
    Attack,
    Vulgar,
    Discrimination,
    Privacy,
    OffTopic,
    ExamAnswers,
    Advertising,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum ReviewAction {
    /// One subject's page, from a course (`course_id`) or from the list.
    Subject {
        subject: Option<String>,
        course_id: Option<String>,
        teacher: Option<String>,
    },
    Browse {
        filter: BrowseFilter,
        sort: BrowseSort,
        offset: u32,
        limit: u32,
    },
    /// A subject's texts; the first look today counts against the reads.
    Texts { subject: String },
    Taken,
    Form {
        subject: Option<String>,
        course_id: Option<String>,
    },
    Submit {
        drafts: Vec<ReviewDraft>,
        accept_terms: bool,
    },
    Delete { subject: String },
    /// After the device's owner check.
    Mine,
    Report { id: String, reason: ReportReason },
    /// Hidden on this device only.
    Hide { id: String },
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum ReviewAnswer {
    Subject { page: SubjectReviews },
    Browse { page: BrowsePage },
    Texts { texts: ReviewTexts },
    /// `quick`: the tags each row offers inline, the overall question's.
    Taken { courses: Vec<TakenCourse>, quick: Vec<String> },
    Form { form: ReviewForm },
    Mine { mine: MyReviews },
    Done,
}
