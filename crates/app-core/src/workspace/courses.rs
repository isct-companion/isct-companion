use super::*;
use app_rules::schedule::course_scope::{enrolments, planned_courses, PlanState};
use app_rules::schedule::lms_placements::{current_lms_placements, restores_lms_timetable};
use app_rules::workspace::dates::Term;

pub(super) fn validate_term(term: &str) -> Result<Term, DataError> {
    Term::parse(term).map_err(|_| "term must use YYYY-1Q..4Q".into())
}

pub(super) fn edit_terms(
    write: &WorkspaceWrite<'_, '_>,
    current: &Value,
    term_id: String,
    add: bool,
) -> Result<(), DataError> {
    validate_term(&term_id)?;
    let mut terms = current
        .get("terms")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    terms.retain(|term| term.as_str() != Some(&term_id));
    if add {
        terms.push(Value::String(term_id.clone()));
        terms.sort_by(|left, right| left.as_str().cmp(&right.as_str()));
        write.save_setting("selectedTerm", &Value::String(term_id))?;
    } else if current.get("selectedTerm").and_then(Value::as_str) == Some(&term_id) {
        // Removing is offered on the quarter on screen, so the view moves: to
        // today's quarter, else to the nearest one listed.
        let listed = || terms.iter().filter_map(Value::as_str);
        let next = current
            .get("currentTerm")
            .and_then(Value::as_str)
            .filter(|today| *today != term_id)
            .or_else(|| listed().rfind(|term| *term < term_id.as_str()))
            .or_else(|| listed().next());
        if let Some(next) = next {
            write.save_setting("selectedTerm", &next.into())?;
        }
    }
    write.save_setting("terms", &Value::Array(terms))
}

pub(super) fn save_course(
    write: &WorkspaceWrite<'_, '_>,
    current: &Value,
    draft: Value,
    term_id: String,
    editing: Option<EditedRow>,
) -> Result<(), DataError> {
    validate_term(&term_id)?;
    let draft = require_object(&draft, "course draft")?;
    let existing = editing
        .as_ref()
        .map(|editing| edited_row(current, "courses", editing))
        .transpose()?;
    // A course from the catalog or the LMS is edited through its overlay
    // row, whose edit version the course carries (`DataStore::view`).
    if let Some(existing) = existing
        .filter(|row| row.pointer("/source/provider").and_then(Value::as_str) != Some("manual"))
    {
        // The school sets the rest. A form that sends it is refused rather
        // than reported saved without it.
        let school = ["code", "credits", "instructionLanguage", "meetings", "url"];
        if school.iter().any(|key| draft.contains_key(*key)) {
            return Err("the school sets this course's code, credits, language and times".into());
        }
        put_course_override(
            write,
            existing,
            ["title", "instructor", "color"]
                .map(|key| (key, draft.get(key).cloned().unwrap_or(Value::Null))),
        )?;
        if let Some(on) = draft.get("onTimetable").and_then(Value::as_bool) {
            set_course_on_timetable(write, current, string(existing, "id")?, on)?;
        }
        return Ok(());
    }
    let mut course = existing.cloned().unwrap_or_else(|| {
        json!({
            "id": Uuid::now_v7().to_string(), "kind":"course", "rev":0,
            "updatedAt":"", "updatedBy":"", "termId":term_id,
            "code":"", "title":"", "instructor":"", "credits":0,
            "creditSplit":{"lecture":0,"exercise":0,"lab":0},
            "instructionLanguage":"other", "color":"#526e91", "meetings":[],
            "source":{"provider":"manual"}
        })
    });
    let object = object_mut(&mut course, "course")?;
    for key in [
        "code",
        "title",
        "instructor",
        "credits",
        "instructionLanguage",
        "color",
        "meetings",
        "url",
    ] {
        if let Some(value) = draft.get(key) {
            object.insert(key.into(), value.clone());
        }
    }
    object.insert("termId".into(), Value::String(term_id.clone()));
    let credits = object.get("credits").and_then(Value::as_f64).unwrap_or(0.0);
    object.insert("creditSplit".into(), json!({"lecture":credits,"exercise":0,"lab":0}));
    let course_id = string(&course, "id")?.to_string();
    write.put("manual_courses", course, None)?;
    let on_timetable = draft
        .get("onTimetable")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    if visible_row(current, "courses", &course_id).is_some() {
        set_course_on_timetable(write, current, &course_id, on_timetable)?;
    } else if on_timetable {
        write.put(
            "manual_memberships",
            json!({"id":Uuid::now_v7().to_string(),"kind":"membership","rev":0,"updatedAt":"","updatedBy":"","termId":term_id,"courseId":course_id,"status":"declared","evidence":{"provider":"manual"}}),
            None,
        )?;
    }
    Ok(())
}

/// Delete manually authored courses, including the personal placements that refer to them.
pub(super) fn delete_course_batch(
    write: &WorkspaceWrite<'_, '_>,
    current: &Value,
    courses: Vec<EditedRow>,
) -> Result<(), DataError> {
    let mut owned = Vec::new();
    for course in courses {
        if edited_row(current, "courses", &course)?["source"]["provider"] == "manual" {
            owned.push(course.id);
        }
    }
    owned.sort_unstable();
    owned.dedup();
    remove_course_plans(write, current, &owned, None)?;
    for id in owned {
        write.delete("manual_courses", &id, None)?;
        remove_manual_memberships(write, current, &id)?;
    }
    Ok(())
}

/// The action is available from a quarter with a live draft. It removes
/// every quarter of that course's draft in that year, after checking the acted-on quarter.
pub(super) fn remove_course_plans_from_term(
    write: &WorkspaceWrite<'_, '_>,
    current: &Value,
    course_ids: &[String],
    term_id: &str,
) -> Result<Vec<Value>, DataError> {
    let term = require_drafts(current, course_ids.iter().map(String::as_str), term_id)?;
    // The same offering planned into another year is another plan.
    remove_course_plans(write, current, course_ids, Some(term.year))
}

/// A draft is acted on from a quarter it is planned in.
fn require_drafts<'a>(
    current: &Value,
    course_ids: impl IntoIterator<Item = &'a str>,
    term_id: &str,
) -> Result<Term, DataError> {
    let term = validate_term(term_id)?;
    let planned = planned_courses(current, term_id);
    if course_ids.into_iter().any(|id| !planned.contains(id)) {
        return Err(DataError::conflict("This course has no draft in the displayed quarter."));
    }
    Ok(term)
}

/// Whether a stored row's quarter is of `year`, read as a quarter; every row
/// when there is no year.
fn of_year(row: &Value, year: Option<i32>) -> bool {
    year.is_none_or(|year| {
        row["termId"]
            .as_str()
            .and_then(|term| Term::parse(term).ok())
            .is_some_and(|term| term.year == year)
    })
}

/// Gives a course's drafts in the year of `term_id` the state `state`, from
/// a quarter that has one. Chosen, it sets the other classes of its course
/// chosen in the year aside as candidates (`chosen_beside`), in the same
/// step: the year plans one class of a course. `confirmed`, the ones the
/// person was asked about, must be those.
pub(super) fn mark_course_plans(
    write: &WorkspaceWrite<'_, '_>,
    current: &Value,
    course_id: &str,
    term_id: &str,
    state: PlanState,
    confirmed: Option<&[String]>,
) -> Result<(), DataError> {
    let term = require_drafts(current, [course_id], term_id)?;
    let plans = |id: &str| -> Result<Vec<&Value>, DataError> {
        Ok(rows(current, "planItems")?
            .filter(|row| row["courseId"] == id)
            .collect())
    };
    if state == PlanState::Planned {
        let subjects = write.subject_index()?;
        let aside = app_rules::finder::chosen_beside(current, &subjects, course_id, term.year);
        if confirmed.is_some_and(|confirmed| {
            let mut confirmed = confirmed.to_vec();
            confirmed.sort();
            confirmed.dedup();
            confirmed != aside
        }) {
            return Err(DataError::conflict(
                "The classes choosing this one keeps as candidates have changed: choose it again.",
            ));
        }
        for other in aside {
            mark_year_plans(write, plans(&other)?, term.year, PlanState::Candidate)?;
        }
    }
    mark_year_plans(write, plans(course_id)?, term.year, state)
}

/// Gives the live drafts among `plans` that are of `year` the state `state`,
/// each as it is stored.
pub(super) fn mark_year_plans<'a>(
    write: &WorkspaceWrite<'_, '_>,
    plans: impl IntoIterator<Item = &'a Value>,
    year: i32,
    state: PlanState,
) -> Result<(), DataError> {
    let state = state.stored();
    for plan in plans
        .into_iter()
        .filter(|row| is_live(row) && of_year(row, Some(year)))
    {
        let Some(mut stored) = write.row("plan_items", string(plan, "id")?)? else {
            continue;
        };
        if stored["state"] != state {
            let expected = revision(&stored);
            stored["state"] = json!(state);
            write.put("plan_items", stored, expected)?;
        }
    }
    Ok(())
}

/// A course taken out of the plan forgets its note once nothing places it any
/// more, so planning it again starts without the old note. A plan in another
/// year, or a registration, keeps it.
pub(super) fn forget_unplaced_notes(
    write: &WorkspaceWrite<'_, '_>,
    current: &Value,
    course_ids: &[String],
    removed: &[Value],
) -> Result<(), DataError> {
    let removed: HashSet<_> = removed
        .iter()
        .filter_map(|row| row["id"].as_str())
        .collect();
    for course_id in course_ids {
        let placed = rows(current, "planItems")?
            .chain(rows(current, "memberships")?)
            .any(|row| {
                is_live(row)
                    && row["courseId"] == course_id.as_str()
                    && row["id"].as_str().is_none_or(|id| !removed.contains(id))
            });
        if !placed && note_of(write, current, course_id)?.is_string() {
            set_note(write, current, course_id, Value::Null)?;
        }
    }
    Ok(())
}

/// The course as an override edits it: as the workspace shows it, else, for
/// one no plan shows any more, its stored personal changes alone.
fn overridable_course(
    write: &WorkspaceWrite<'_, '_>,
    current: &Value,
    course_id: &str,
) -> Result<Value, DataError> {
    if let Some(course) = visible_row(current, "courses", course_id) {
        return Ok(course.clone());
    }
    let mut overrides = write
        .rows("course_overrides")?
        .into_iter()
        .find(|row| is_live(row) && row["courseId"] == course_id)
        .unwrap_or_else(|| json!({}));
    if let Some(fields) = overrides.as_object_mut() {
        for meta in ["id", "rev", "updatedAt", "updatedBy", "deletedAt"] {
            fields.remove(meta);
        }
    }
    Ok(json!({ "id": course_id, "overrides": overrides }))
}

/// The person's note on a course, or null.
pub(super) fn note_of(
    write: &WorkspaceWrite<'_, '_>,
    current: &Value,
    course_id: &str,
) -> Result<Value, DataError> {
    let course = overridable_course(write, current, course_id)?;
    Ok(course["overrides"]["note"].clone())
}

pub(super) fn set_note(
    write: &WorkspaceWrite<'_, '_>,
    current: &Value,
    course_id: &str,
    note: Value,
) -> Result<(), DataError> {
    let course = overridable_course(write, current, course_id)?;
    put_course_override(write, &course, [("note", note)])
}

/// Removes the drafts of `course_ids` of `year` (of every year when there is
/// none), answering each as it was.
fn remove_course_plans(
    write: &WorkspaceWrite<'_, '_>,
    current: &Value,
    course_ids: &[String],
    year: Option<i32>,
) -> Result<Vec<Value>, DataError> {
    let ids: HashSet<_> = course_ids.iter().map(String::as_str).collect();
    remove_catalog_plans(
        write,
        rows(current, "planItems")?.filter(|row| {
            row["courseId"].as_str().is_some_and(|id| ids.contains(id)) && of_year(row, year)
        }),
    )
}

fn remove_manual_memberships(
    write: &WorkspaceWrite<'_, '_>,
    current: &Value,
    course_id: &str,
) -> Result<(), DataError> {
    for row in rows(current, "memberships")?.filter(|row| {
        is_live(row) && row["courseId"] == course_id && row["evidence"]["provider"] == "manual"
    }) {
        write.delete("manual_memberships", string(row, "id")?, revision(row))?;
    }
    Ok(())
}

pub(super) fn is_live(row: &Value) -> bool {
    row.get("deletedAt").is_none_or(Value::is_null)
}

/// One overlay row holds every personal change to a non-manual course. Each
/// edit replaces only its own fields after the caller checks the form baseline.
pub(super) fn put_course_override<const N: usize>(
    write: &WorkspaceWrite<'_, '_>,
    course: &Value,
    changes: [(&str, Value); N],
) -> Result<(), DataError> {
    let id = string(course, "id")?;
    let mut overlay = course
        .get("overrides")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    for (key, value) in changes {
        overlay.insert(key.into(), value);
    }
    overlay.insert(
        "sourceKey".into(),
        Value::from(
            course
                .get("sourceKey")
                .and_then(Value::as_str)
                .unwrap_or(id),
        ),
    );
    overlay.insert("courseId".into(), Value::from(id));
    let target = write.overlay_id("course_overrides", course)?;
    overlay.insert("id".into(), target.into());
    write
        .put("course_overrides", Value::Object(overlay), None)
        .map(|_| ())
}

/// The longest note on a course: a timetable block shows a line or two of it.
const NOTE_CHARS: usize = 200;

pub(super) fn set_timetable_note(
    write: &WorkspaceWrite<'_, '_>,
    current: &Value,
    course_id: &str,
    note: &str,
) -> Result<(), DataError> {
    let course = visible_row(current, "courses", course_id)
        .ok_or_else(|| "course was not found".to_string())?;
    let note = note.trim();
    if note.chars().count() > NOTE_CHARS {
        return Err(DataError::InvalidInput(format!(
            "a course note holds up to {NOTE_CHARS} characters"
        )));
    }
    let note = (!note.is_empty()).then_some(note);
    put_course_override(write, course, [("note", json!(note))])
}

/// Stores a room for every week of the class session `key` names.
pub(super) fn save_weekly_room(
    write: &WorkspaceWrite<'_, '_>,
    current: &Value,
    school: &app_rules::schedule::school_reads::SchoolReads,
    key: &str,
    room: &str,
    scope: app_rules::schedule::class_room::RoomScope,
) -> Result<(), DataError> {
    use app_rules::schedule::class_room::{weekly_room, WeeklyRoom};
    let course = |id: &str| {
        visible_row(current, "courses", id).ok_or_else(|| "course was not found".to_string())
    };
    match weekly_room(current, &school.rooms, key, room, scope)? {
        WeeklyRoom::Own { course_id, meetings } => {
            let mut row = course(&course_id)?.clone();
            row["meetings"] = meetings;
            write.put("manual_courses", row, None).map(|_| ())
        }
        WeeklyRoom::Overlay { course_id, rooms } => {
            put_course_override(write, course(&course_id)?, [("rooms", rooms)])
        }
    }
}

pub(super) fn set_course_on_timetable(
    write: &WorkspaceWrite<'_, '_>,
    current: &Value,
    course_id: &str,
    on: bool,
) -> Result<(), DataError> {
    let course = visible_row(current, "courses", course_id)
        .ok_or_else(|| "course was not found".to_string())?;
    if course["source"]["provider"] == "manual" {
        if !on {
            return remove_manual_memberships(write, current, course_id);
        }
        let placed = enrolments(current).any(|row| row.is_manual() && row.course_id == course_id);
        if !placed {
            let term = string(course, "termId")?;
            write.put(
                "manual_memberships",
                json!({"kind":"membership","termId":term,"courseId":course_id,
                "status":"declared","evidence":{"provider":"manual"}}),
                None,
            )?;
        }
        return Ok(());
    }

    // The LMS visibility preference is per source course and quarter. The
    // timetable toggle applies to every known quarter of the selected course.
    let choices = write.rows("manual_memberships")?;
    let lms_placements = current_lms_placements(current);
    for row in rows(current, "memberships")?.filter(|row| {
        row["courseId"] == course_id
            && is_live(row) != on
            && row["id"]
                .as_str()
                .is_some_and(|id| lms_placements.contains(id))
    }) {
        let id = string(row, "id")?;
        if on {
            write.put("manual_memberships", row.clone(), revision(row))?;
        } else {
            if let Some(prior_hide) = choices.iter().find(|choice| choice["id"] == id) {
                for legacy in choices
                    .iter()
                    .filter(|choice| restores_lms_timetable(choice, prior_hide))
                {
                    write.delete("manual_memberships", string(legacy, "id")?, revision(legacy))?;
                }
            }
            // LMS supplies the live row. Save the preference under the same
            // identity so new school evidence cannot change the selection.
            let saved = write.put("manual_memberships", row.clone(), None)?;
            write.delete("manual_memberships", id, revision(&saved))?;
        }
    }
    Ok(())
}
