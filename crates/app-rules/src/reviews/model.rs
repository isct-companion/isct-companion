//! Course reviews as shells see and ask for them. Labels come from the
//! shared catalogs: a tag `t` is `courseReviews.tag.<t>`, a row `r` is
//! `courseReviews.row.<r>`.
use crate::error::ErrorCode;
use serde::{Deserialize, Serialize};
#[cfg(feature = "ts")]
use ts_rs::TS;

/// People of one year, newest first in every list.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct YearCount {
    /// None where the author did not state it.
    pub year: Option<u16>,
    pub count: u32,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub enum ReportKind {
    Final,
    Midterm,
    EveryClass,
    /// A report the text says no more of.
    Other,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub enum LengthUnit {
    /// Japanese or Chinese characters.
    Characters,
    /// English words.
    Words,
    Pages,
}

/// A small line under "has reports" or "materials allowed".
#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum TagDetail {
    /// How long a report is, as the range of what was said. An end no one
    /// named is none.
    Length {
        report: ReportKind,
        unit: LengthUnit,
        low: Option<u32>,
        high: Option<u32>,
        count: u32,
    },
    /// Something that may be brought into the exam: a `bring.*` tag.
    Bring { tag: String, count: u32 },
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct TagCount {
    pub tag: String,
    pub count: u32,
    /// The part of the people who said it, 0 to 1: how strongly it is shaded.
    pub share: f32,
    pub details: Vec<TagDetail>,
}

/// One part of a bar, its place given from 0 to 1 of the bar's width.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct Segment {
    pub tag: String,
    pub count: u32,
    pub start: f32,
    pub length: f32,
}

/// A question with opposite answers, as a bar with two sides around its
/// middle. A side no one chose has the length 0; nothing is concluded for the
/// reader.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct OpposedRow {
    pub row: String,
    pub left: Segment,
    /// The answer in between, where someone gave it.
    pub middle: Option<Segment>,
    pub right: Segment,
}

/// Answers without an opposite, most given first:
/// `courseReviews.group.<group>`.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct TagGroup {
    pub group: String,
    pub tags: Vec<TagCount>,
}

/// The answers to one question of the form.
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
pub struct GradeBand {
    /// `fail`, `60`, `70`, `80` or `90`: `courseReviews.band.<band>`.
    pub band: String,
    pub count: u32,
    /// The part of the marks in it, 0 to 1: its shade or its column's height.
    pub share: f32,
}

/// Self-reported grades of one teacher, or of teachers who taught together.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct GradeBands {
    pub bands: Vec<GradeBand>,
    /// Passed or recognized without a mark; in no band.
    pub passed: u32,
    /// Few people answered: say it may not be accurate.
    pub few: bool,
}

/// What was said of one teacher over some years: what a page shows at once.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct ReviewPeriod {
    /// The one year; none for all years after 2021 together, or for 2021 and
    /// before.
    pub year: Option<u16>,
    /// 2021 and before, never counted with the later years: many exams were
    /// online.
    pub early: bool,
    pub people: u32,
    /// Few people answered: say it may not be accurate.
    pub few: bool,
    pub opposed: Vec<OpposedRow>,
    pub groups: Vec<TagGroup>,
    pub grades: Option<GradeBands>,
    /// The reviews with a text, newest year first.
    pub texts: Vec<PeriodText>,
}

/// A `ReviewText` by its id, and the year its author took the course.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct PeriodText {
    pub id: String,
    pub year: Option<u16>,
}

/// One teacher's line of the comparison: their recent years together, or 2021
/// and before where there is nothing later, which is then said.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct ComparedTeacher {
    pub people: u32,
    pub early: bool,
    pub recommend: Option<OpposedRow>,
    /// Empty where no one gave a mark.
    pub bands: Vec<GradeBand>,
}

/// One teacher, or teachers who taught together where no one was singled
/// out. Counts of two blocks are never added.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct TeacherBlock {
    /// Empty where the author named no teacher.
    pub teachers: Vec<String>,
    /// Shares a teacher with the class the page was opened from; such blocks
    /// come first.
    pub this_class: bool,
    pub compared: ComparedTeacher,
    /// The later years together where there are several, each of them, then
    /// 2021 and before. Never empty.
    pub periods: Vec<ReviewPeriod>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct SubjectReviews {
    pub subject: String,
    pub title: String,
    pub codes: Vec<String>,
    pub blocks: Vec<TeacherBlock>,
    /// The teachers of the class the page was opened from, when none of
    /// `blocks` is about them.
    pub class_unreviewed: Vec<String>,
    /// This person has reviewed the subject, so writing edits that review.
    pub reviewed: bool,
    /// Reviews with a text; reading them counts against the day's reads.
    pub texts: u32,
    /// The texts were read today and are kept on this device.
    pub texts_read: bool,
    /// The day of the review file shown; none when this device has none yet.
    pub file_day: Option<String>,
    /// Reviews are for people with an anonymous identity, and this device
    /// has none.
    pub needs_identity: bool,
}

/// What one of a class's teachers was said to be like in recent years, for a
/// row of the course finder: the same few questions for every course, so rows
/// compare.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct ReviewBrief {
    pub teachers: Vec<String>,
    pub people: Vec<YearCount>,
    pub rows: Vec<TagRow>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct ReviewText {
    pub id: String,
    pub lang: String,
    pub body: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct ReviewTexts {
    pub texts: Vec<ReviewText>,
    /// Subjects whose texts can still be read today, once few are left.
    pub reads_left: Option<u32>,
}

/// The tags a list can be filtered by. A subject passes when it is the
/// answer most people gave on that question about one of its teachers.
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
impl BrowseTag {
    /// As the filters list them.
    pub(crate) const ALL: [Self; 5] = [
        Self::NoExam,
        Self::NoAttendance,
        Self::LightWork,
        Self::OpenBook,
        Self::LikePastPapers,
    ];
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
    /// Up to three facts on which every teacher's reviews agree.
    pub tags: Vec<String>,
    /// With a tag filter on: the teachers it holds for, one entry for each
    /// teacher or group who taught together.
    pub matched_teachers: Vec<String>,
    /// Taken this quarter; listed first when nothing is typed.
    pub current: bool,
    /// The words typed find one class of several, as its teacher or "English
    /// Class" does: its offering id. The row then has that class's title and
    /// teachers, and opens the page with it as `course_id`.
    pub class_id: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct BrowsePage {
    pub rows: Vec<BrowseRow>,
    pub total: u32,
    /// How many rows "with reviews" would leave beside the other filters.
    pub reviewed: u32,
    /// The same for each tag beside those chosen.
    pub tags: Vec<BrowseTagCount>,
    /// As in `SubjectReviews`.
    pub needs_identity: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct BrowseTagCount {
    pub tag: BrowseTag,
    pub count: u32,
}

/// One question of the form, shown one at a time.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct FormQuestion {
    pub row: String,
    pub tags: Vec<String>,
    /// One answer, which leads on to the next question; or any number.
    pub single: bool,
    /// Asks for the author's own mark instead of tags.
    pub score: bool,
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

/// A draft after a change (`ReviewAction::Check`): what it is asked now and
/// whether it can be sent.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct DraftCheck {
    /// Without the answers to questions no longer asked.
    pub draft: ReviewDraft,
    pub questions: Vec<FormQuestion>,
    pub sendable: bool,
    pub text_used: u32,
    pub text_limit: u32,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct ReviewForm {
    pub subject: String,
    pub title: String,
    /// Filled from the course, or from the author's earlier review.
    pub check: DraftCheck,
    /// The person's mark in the school's records on this device. It is sent
    /// only once they confirm it.
    pub own_score: Option<u8>,
    /// The teachers that may be named: the class's, or the subject's.
    pub teacher_choices: Vec<String>,
    /// Classes differ in teachers, so naming one narrows to one class.
    pub teachers_narrow: bool,
    /// The terms must be accepted before a first text is sent.
    pub terms_accepted: bool,
    /// The author already reviewed this subject, sent or not: the form edits
    /// it and can delete it.
    pub existing: bool,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub enum ReviewState {
    /// Still on this device.
    Unsent,
    /// The service did not take it; its author changes or deletes it.
    Refused,
    /// Waiting for a person to look at it.
    Pending,
    /// Public within three days.
    Waiting,
    Public,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct MyReview {
    pub draft: ReviewDraft,
    pub title: String,
    /// Tags the model added from the text, which the author may take back.
    pub ai_tags: Vec<String>,
    /// Tags a moderator took off, which do not fit the text.
    pub removed_tags: Vec<String>,
    /// None when its text was returned and it says nothing else.
    pub state: Option<ReviewState>,
    /// Why the service refused it as it is.
    pub refused: Option<ErrorCode>,
    /// Why its text is not public, as a fixed reason code. It does not
    /// hold back the tags and the grade.
    pub reason: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct MyReviews {
    /// This device has no identity to have written any under.
    pub needs_identity: bool,
    pub reviews: Vec<MyReview>,
    /// Suspended until this day.
    pub suspended_until: Option<String>,
    /// What someone suspended by mistake passes on to the developers.
    pub suspension_code: Option<String>,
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
    /// Takes an overall answer and a mark in place: a subject has one review,
    /// so one taken again or over two quarters takes them where it was last.
    pub quick: bool,
    /// As in `ReviewForm`.
    pub own_score: Option<u8>,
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
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ReviewAction {
    /// One subject's page, from the list or from a course (`course_id`): one
    /// of the person's, or a class of the catalog by its offering id.
    Subject {
        subject: Option<String>,
        course_id: Option<String>,
    },
    Browse {
        filter: BrowseFilter,
        offset: u32,
        limit: u32,
    },
    /// A subject's texts; the first look today counts against the reads.
    Texts {
        subject: String,
    },
    Taken,
    Form {
        subject: Option<String>,
        course_id: Option<String>,
    },
    /// The form after a change to its draft.
    Check {
        draft: ReviewDraft,
    },
    Submit {
        drafts: Vec<ReviewDraft>,
        accept_terms: bool,
    },
    /// Answers given on the rows of "review my courses". One for a subject
    /// reviewed since is left out: it would replace that review.
    SubmitQuick {
        drafts: Vec<ReviewDraft>,
    },
    Delete {
        subject: String,
    },
    /// Takes back one tag the model added to an own review.
    DropAiTag {
        subject: String,
        tag: String,
    },
    /// After the device's owner check.
    Mine,
    Report {
        id: String,
        reason: ReportReason,
    },
    /// Hidden on this device only.
    Hide {
        id: String,
    },
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ReviewAnswer {
    Subject {
        page: SubjectReviews,
    },
    Browse {
        page: BrowsePage,
    },
    Texts {
        texts: ReviewTexts,
    },
    /// `term`: the quarter to open at. `quick`: the tags each row offers
    /// inline, the overall question's.
    Taken {
        term: Option<String>,
        courses: Vec<TakenCourse>,
        quick: Vec<String>,
        /// The list opens without an identity; writing needs one.
        needs_identity: bool,
    },
    Form {
        form: ReviewForm,
    },
    Check {
        check: DraftCheck,
    },
    Mine {
        mine: MyReviews,
    },
    Done,
}
