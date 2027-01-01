//! The quarters the LMS puts a course on, and the person's choice to show or
//! hide each.
use crate::workspace::contracts::{Membership, MembershipStatus, SourceProvider, Workspace};
use crate::workspace::dates::Term;
use crate::workspace::rows::{self, Stored};
use crate::workspace::school_records::LmsCourseRecord;
use std::collections::HashSet;

pub(crate) fn membership_id(lms_id: u64, term: &str) -> String {
    format!("lms-membership:{lms_id}:{term}")
}

/// The quarters of its own academic year the LMS puts a course on.
pub(crate) fn timetable_terms(lms: &LmsCourseRecord) -> Vec<String> {
    let Some(year) = lms.year.filter(|year| (2000..2100).contains(year)) else {
        return Vec::new();
    };
    let of_year = format!("{year}-");
    let mut terms = lms_terms(lms);
    terms.retain(|term| term.starts_with(&of_year));
    terms
}

/// A hiding preference survives a term disappearing from LMS. It can only
/// be changed by the timetable control while that term exists in LMS.
pub fn current_lms_placements(workspace: &Workspace) -> HashSet<String> {
    let mut ids = HashSet::new();
    for lms in listed_courses(workspace) {
        let terms = timetable_terms(lms);
        ids.extend(terms.iter().map(|term| membership_id(lms.lms_id, term)));
    }
    ids
}

/// The courses the LMS lists and does not hide.
pub(crate) fn listed_courses(workspace: &Workspace) -> impl Iterator<Item = &LmsCourseRecord> {
    rows::visible(&workspace.lms_courses).filter(|lms| !lms.hidden)
}

pub(crate) fn is_lms_timetable_membership(row: &Membership) -> bool {
    row.evidence.provider == SourceProvider::Lms && row.meta.id.starts_with("lms-membership:")
}

/// Older versions restored LMS visibility by writing a local declaration
/// for the same course and quarter after the explicit hide. The existing
/// declaration keeps that choice until the user hides the slot again.
pub fn restores_lms_timetable(declaration: &Membership, hide: &Membership) -> bool {
    is_lms_timetable_membership(hide)
        && hide.is_deleted()
        && !declaration.is_deleted()
        && declaration.is_manual()
        && declaration.status == MembershipStatus::Declared
        && declaration.course_id == hide.course_id
        && declaration.term_id == hide.term_id
        && declaration.meta.updated_at >= hide.meta.updated_at
}

pub fn hides_lms_timetable(row: &Membership, choices: &[Membership]) -> bool {
    is_lms_timetable_membership(row)
        && row.is_deleted()
        && !choices
            .iter()
            .any(|choice| restores_lms_timetable(choice, row))
}

/// Local restoration declarations belong to their LMS placement. When LMS
/// removes the term, the declaration alone cannot put a course on it.
pub fn visible_choices(choices: &[Membership]) -> impl Iterator<Item = &Membership> {
    let hides: Vec<_> = choices
        .iter()
        .filter(|row| is_lms_timetable_membership(row))
        .collect();
    choices.iter().filter(move |row| {
        if is_lms_timetable_membership(row) {
            hides_lms_timetable(row, choices)
        } else {
            !hides.iter().any(|hide| restores_lms_timetable(row, hide))
        }
    })
}

/// Quarters an LMS course is on. Category metadata bootstraps old caches; a
/// captured grid then owns its quarter: a list means present (including
/// non-weekly), none means confirmed absent.
pub(crate) fn lms_terms(lms: &LmsCourseRecord) -> Vec<String> {
    let captured = lms.timetables.iter().filter(|(_, grid)| grid.is_some());
    let category = lms.year.into_iter().flat_map(|year| {
        let quarters = lms.quarters.iter();
        quarters.map(move |quarter| format!("{year}-{quarter}"))
    });
    let mut terms: Vec<String> = captured
        .map(|(term, _)| term.clone())
        .chain(category)
        .filter(|term| Term::parse(term).is_ok())
        .filter(|term| !matches!(lms.timetables.get(term), Some(None)))
        .collect();
    terms.sort();
    terms.dedup();
    terms
}
