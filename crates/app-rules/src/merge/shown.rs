//! The last step of a view: what the merged records show, in the content
//! language, with the colours, rooms and clocks of this moment.
use crate::error::RuleError;
use crate::schedule::calendar::current_term_for;
use crate::schedule::class_room::apply;
use crate::school::lms::decode_entities;
use crate::text::locale::{ContentLanguage, Localized};
use crate::workspace::contracts::{Course, Workspace};
use crate::workspace::dates::Term;
use crate::workspace::periods::{clock_for_periods, teaching_periods, TeachingPeriod};
use chrono::NaiveDate;

/// Completes the workspace as read: its courses as shown and the current term
/// on `today`.
pub fn complete(workspace: &mut Workspace, today: NaiveDate) -> Result<(), RuleError> {
    let language = workspace.settings.language();
    for course in &mut workspace.courses {
        name(course, language);
        course.color = course.display_color();
    }

    let mut current = current_term_for(workspace, today);
    // Older clients could save 0999-1Q. With no calendar the selection also
    // supplied the current term. Repair the view only, using the first-launch
    // default when the calendar supplied no usable term.
    if Term::parse(&workspace.selected_term).is_err() {
        if current == workspace.selected_term {
            current = Term::by_month(today).to_string();
        }
        workspace.selected_term.clone_from(&current);
    }
    workspace.current_term = current;
    let terms = workspace.terms.iter_mut();
    terms.for_each(|terms| terms.retain(|term| Term::parse(term).is_ok()));

    let teaching_periods = teaching_periods(workspace)?;
    for course in &mut workspace.courses {
        set_clocks(course, &teaching_periods);
        // After the clocks: a slot is named by its meeting.
        apply(course);
    }
    Ok(())
}

/// Shows the course's name and teacher in the content language; `names` keeps
/// both for the next switch. The person's own name for it wins.
fn name(course: &mut Course, language: ContentLanguage) {
    let names = course.names.as_ref();
    let own = course.overrides.as_ref();
    let shown = |name: Option<&Localized>, stored: &str, own: Option<&String>| {
        if let Some(own) = own.filter(|own| !own.is_empty()) {
            return own.clone();
        }
        let name = name.and_then(|name| name.pick(language));
        decode_entities(name.unwrap_or(stored))
    };
    let title = shown(
        names.map(|names| &names.title),
        &course.title,
        own.and_then(|own| own.title.as_ref()),
    );
    let instructor = shown(
        names.map(|names| &names.instructor),
        &course.instructor,
        own.and_then(|own| own.instructor.as_ref()),
    );
    (course.title, course.instructor) = (title, instructor);
}

/// Shows a meeting at the clock its periods have in the current profile table,
/// even when an older generated clock is still stored. A meeting without periods
/// has a clock of its own.
fn set_clocks(course: &mut Course, teaching_periods: &[TeachingPeriod]) {
    for meeting in &mut course.meetings {
        let (first, last) = (meeting.periods.iter().min(), meeting.periods.iter().max());
        let (Some(first), Some(last)) = (first, last) else {
            continue;
        };
        if let Ok((start, end)) = clock_for_periods(teaching_periods, [*first, *last]) {
            meeting.start_time = start.to_owned();
            meeting.end_time = end.to_owned();
        }
    }
}

#[cfg(test)]
#[path = "../tests/merge__shown.rs"]
mod tests;
