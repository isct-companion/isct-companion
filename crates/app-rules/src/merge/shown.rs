//! The last step of a view: what the merged records show, in the content
//! language, with the colours, rooms and clocks of this moment.
use crate::error::RuleError;
use crate::schedule::calendar::current_term_for;
use crate::schedule::class_room::apply;
use crate::text::locale::{pick, ContentLanguage};
use crate::workspace::colors::display_color;
use crate::workspace::dates::Term;
use crate::workspace::periods::{clock_for_periods, teaching_periods};
use crate::workspace::records::normalize_optional_nulls;
use chrono::NaiveDate;
use serde_json::Value;

/// Completes the workspace as read: its courses as shown, the current term on
/// `today`, and optional fields without a value left out.
pub fn complete(workspace: &mut Value, today: NaiveDate) -> Result<(), RuleError> {
    // Courses read in the content language; `names` keeps both for the
    // next switch.
    let language = ContentLanguage::of(workspace);
    let shown = |names: Option<&Value>, stored: &Value| {
        pick(names, language)
            .or_else(|| stored.as_str())
            .unwrap_or_default()
            .to_owned()
    };
    for course in workspace["courses"].as_array_mut().into_iter().flatten() {
        for field in ["title", "instructor"] {
            let text = shown(course.pointer(&format!("/names/{field}")), &course[field]);
            course[field] = crate::school::lms::decode_entities(&text).into();
            // The person's own name for it wins; every shell shows this.
            if let Some(renamed) = course
                .pointer(&format!("/overrides/{field}"))
                .and_then(Value::as_str)
                .filter(|renamed| !renamed.is_empty())
            {
                course[field] = renamed.into();
            }
        }
        course["color"] = display_color(course).into();
    }

    let mut current = current_term_for(workspace, today)
        .ok_or_else(|| "current academic term is not configured".to_string())?;
    // Older clients could save 0999-1Q. With no calendar the selection also
    // supplied the current term. Repair the view only, using the first-launch
    // default when the calendar supplied no usable term.
    if let Some(selected) = workspace["selectedTerm"]
        .as_str()
        .filter(|term| Term::parse(term).is_err())
    {
        if current == selected {
            current = Term::by_month(today).to_string();
        }
        workspace["selectedTerm"] = Value::String(current.clone());
    }
    workspace["currentTerm"] = Value::String(current);
    if let Some(terms) = workspace.get_mut("terms").and_then(Value::as_array_mut) {
        terms.retain(|term| term.as_str().is_some_and(|id| Term::parse(id).is_ok()));
    }
    normalize_optional_nulls(workspace);
    normalize_meeting_clocks(workspace)?;
    // After the clocks: a slot is named by a meeting its type can read.
    for course in workspace["courses"].as_array_mut().into_iter().flatten() {
        apply(course);
    }
    Ok(())
}

fn normalize_meeting_clocks(workspace: &mut Value) -> Result<(), RuleError> {
    let teaching_periods = teaching_periods(workspace)?;
    let Some(courses) = workspace.get_mut("courses").and_then(Value::as_array_mut) else {
        return Ok(());
    };
    for meeting in courses
        .iter_mut()
        .filter_map(|course| course.get_mut("meetings"))
        .filter_map(Value::as_array_mut)
        .flatten()
    {
        let Some(periods) = meeting.get("periods").and_then(Value::as_array) else {
            continue;
        };
        // An empty period list is an explicit custom clock. Period-backed
        // rows are projected through the current profile table even when an
        // older generated clock is still present in storage.
        if periods.is_empty() {
            continue;
        }
        let mut periods = periods.iter().filter_map(Value::as_u64);
        let Some(first) = periods.next() else {
            continue;
        };
        let (minimum, maximum) = periods.fold((first, first), |(minimum, maximum), value| {
            (minimum.min(value), maximum.max(value))
        });
        let (Ok(minimum), Ok(maximum)) = (u8::try_from(minimum), u8::try_from(maximum)) else {
            continue;
        };
        if let Ok((start, end)) = clock_for_periods(&teaching_periods, [minimum, maximum]) {
            if let Some(object) = meeting.as_object_mut() {
                object.insert("startTime".into(), Value::String(start.into()));
                object.insert("endTime".into(), Value::String(end.into()));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/merge__shown.rs"]
mod tests;
