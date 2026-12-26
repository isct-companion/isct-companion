//! Course reviews without their service: the tag table the form and the pages
//! share, which questions a draft is asked, the pages built from the review
//! file, and the person's own courses as subjects. Fetching, sending and the
//! anonymous identity are `app-core`'s.
mod browse;
mod courses;
mod file;
mod form;
mod model;
mod tags;

pub use browse::{page as browse_page, CatalogClass, Sources};
pub use courses::{
    course_subject, current_subjects, own_score, taken_courses, taken_subject, CourseSubject,
};
pub use file::ReviewFile;
pub use form::{check, settle};
pub use model::*;
pub use tags::overall;

#[cfg(feature = "ts")]
pub fn declarations(cfg: &ts_rs::Config) -> Vec<String> {
    use ts_rs::TS;
    vec![
        ReviewSource::decl(cfg),
        YearCount::decl(cfg),
        ReportKind::decl(cfg),
        LengthUnit::decl(cfg),
        TagDetail::decl(cfg),
        TagCount::decl(cfg),
        TagRow::decl(cfg),
        GradeBand::decl(cfg),
        GradeBands::decl(cfg),
        ReviewPeriod::decl(cfg),
        TeacherBlock::decl(cfg),
        SubjectReviews::decl(cfg),
        ReviewBrief::decl(cfg),
        ReviewText::decl(cfg),
        ReviewTexts::decl(cfg),
        BrowseSort::decl(cfg),
        BrowseTag::decl(cfg),
        BrowseFilter::decl(cfg),
        BrowseRow::decl(cfg),
        BrowsePage::decl(cfg),
        FormQuestion::decl(cfg),
        ReviewDraft::decl(cfg),
        DraftCheck::decl(cfg),
        ReviewForm::decl(cfg),
        TextState::decl(cfg),
        MyReview::decl(cfg),
        MyReviews::decl(cfg),
        TakenCourse::decl(cfg),
        ReportReason::decl(cfg),
        ReviewAction::decl(cfg),
        ReviewAnswer::decl(cfg),
    ]
}
