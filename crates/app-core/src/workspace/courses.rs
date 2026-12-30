use super::*;
use app_rules::schedule::course_scope::enrolments;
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
        let own = course_override(write, string(existing, "id")?)?;
        // What the form showed and the person left is no choice of theirs.
        let written = |key: &&str| {
            let shown = own
                .get(*key)
                .is_none_or(Value::is_null)
                .then(|| existing.get(*key));
            draft
                .get(*key)
                .filter(|value| shown.flatten() != Some(*value))
        };
        put_course_override(
            write,
            existing,
            ["title", "instructor", "color"]
                .map(|key| (key, written(&key).cloned().unwrap_or(Value::Null))),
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
    remove_course_plans(write, current, &owned)?;
    for id in owned {
        write.delete("manual_courses", &id, None)?;
        remove_manual_memberships(write, current, &id)?;
    }
    Ok(())
}

/// The action is available from a quarter with a live draft. It removes
/// every quarter of that course's draft, after checking the acted-on quarter.
pub(super) fn remove_course_plans_from_term(
    write: &WorkspaceWrite<'_, '_>,
    current: &Value,
    course_ids: &[String],
    term_id: &str,
) -> Result<(), DataError> {
    validate_term(term_id)?;
    let planned = app_rules::schedule::course_scope::planned_courses(current, term_id);
    if course_ids.iter().any(|id| !planned.contains(id.as_str())) {
        return Err(DataError::conflict("This course has no draft in the displayed quarter."));
    }
    remove_course_plans(write, current, course_ids)
}

fn remove_course_plans(
    write: &WorkspaceWrite<'_, '_>,
    current: &Value,
    course_ids: &[String],
) -> Result<(), DataError> {
    let ids: HashSet<_> = course_ids.iter().map(String::as_str).collect();
    remove_catalog_plans(
        write,
        rows(current, "planItems")?
            .filter(|row| row["courseId"].as_str().is_some_and(|id| ids.contains(id))),
    )
    .map(|_| ())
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

/// The person's own changes to the course `id`, as stored. What the course
/// shows can come from elsewhere, such as the colour of the same subject in
/// another year.
fn course_override(
    write: &WorkspaceWrite<'_, '_>,
    id: &str,
) -> Result<Map<String, Value>, DataError> {
    let rows = write.rows("course_overrides")?;
    let own = rows
        .iter()
        .find(|row| is_live(row) && row["courseId"] == id);
    Ok(own.and_then(Value::as_object).cloned().unwrap_or_default())
}

/// One overlay row holds every personal change to a non-manual course. Each
/// edit replaces only its own fields after the caller checks the form baseline.
pub(super) fn put_course_override<const N: usize>(
    write: &WorkspaceWrite<'_, '_>,
    course: &Value,
    changes: [(&str, Value); N],
) -> Result<(), DataError> {
    let id = string(course, "id")?;
    let mut overlay = course_override(write, id)?;
    for (key, value) in changes {
        overlay.insert(key.into(), value);
    }
    let source_key = course.get("sourceKey").and_then(Value::as_str);
    overlay.insert("sourceKey".into(), source_key.unwrap_or(id).into());
    overlay.insert("courseId".into(), id.into());
    write
        .put("course_overrides", Value::Object(overlay), None)
        .map(|_| ())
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
