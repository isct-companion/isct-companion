//! Course reviews without their service: the tag table the form and the pages
//! share, which questions a draft is asked, the pages built from the review
//! file, and the person's own courses as subjects. Fetching, sending and the
//! anonymous identity are `app-core`'s.
mod counts;
mod courses;
mod file;
mod form;
mod layout;
mod model;
pub(crate) mod tags;

pub(crate) use courses::names_someone;
pub use courses::{
    class_subject, course_subject, current_subjects, own_score, taken_courses, taken_subject,
    taken_term, CourseSubject,
};
pub(crate) use file::Leaders;
pub use file::ReviewFile;
pub use form::{check, settle};
pub use model::*;
pub use tags::overall;

#[cfg(feature = "ts")]
pub fn declarations(cfg: &ts_rs::Config) -> Vec<String> {
    use ts_rs::TS;
    vec![
        YearCount::decl(cfg),
        ReportKind::decl(cfg),
        LengthUnit::decl(cfg),
        TagDetail::decl(cfg),
        TagCount::decl(cfg),
        Segment::decl(cfg),
        OpposedRow::decl(cfg),
        TagGroup::decl(cfg),
        TagRow::decl(cfg),
        GradeBand::decl(cfg),
        GradeBands::decl(cfg),
        ReviewPeriod::decl(cfg),
        PeriodText::decl(cfg),
        ComparedTeacher::decl(cfg),
        TeacherBlock::decl(cfg),
        SubjectReviews::decl(cfg),
        ReviewBrief::decl(cfg),
        ReviewText::decl(cfg),
        ReviewTexts::decl(cfg),
        BrowseTag::decl(cfg),
        BrowseFilter::decl(cfg),
        BrowseRow::decl(cfg),
        BrowseTagCount::decl(cfg),
        BrowsePage::decl(cfg),
        FormQuestion::decl(cfg),
        ReviewDraft::decl(cfg),
        DraftCheck::decl(cfg),
        ReviewForm::decl(cfg),
        ReviewState::decl(cfg),
        MyReview::decl(cfg),
        MyReviews::decl(cfg),
        TakenCourse::decl(cfg),
        ReportReason::decl(cfg),
        ReviewAction::decl(cfg),
        ReviewAnswer::decl(cfg),
    ]
}
