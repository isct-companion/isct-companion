use super::*;
use app_rules::{
    finder::{add_refusal, move_refusal, serves, takes_over_trial},
    merge::catalog::{catalog_meetings, catalog_plan_terms, planned_catalog_course},
    schedule::{course_scope::PlanState, plan_rows::plan_rows},
    text::locale::ContentLanguage,
    workspace::{
        records::{string, visible_by_id},
        study_profile::{catalog_course_eligibility, ineligibility_message},
    },
};

/// Where a catalog add planned one course in one quarter.
#[cfg_attr(not(feature = "agent"), allow(dead_code))]
pub(crate) struct CatalogPlacement {
    pub(crate) course_id: String,
    pub(crate) plan_id: String,
    pub(crate) term_id: String,
}

/// The stored offerings of `ids`, each still in the catalog.
fn catalog_offerings<'a>(
    write: &WorkspaceWrite<'_, '_>,
    ids: impl IntoIterator<Item = &'a str>,
) -> Result<Vec<Value>, DataError> {
    ids.into_iter()
        .map(|id| {
            write.catalog_row(id)?.ok_or_else(|| {
                DataError::InvalidInput(format!("catalog offering {id} is no longer available"))
            })
        })
        .collect()
}

/// Adds the stored offerings of `ids` to `term_id` (`check_new_classes`),
/// each a class of the timetable the year they were picked in is planned
/// from: one of a timetable since replaced is picked again.
pub(super) fn add_catalog_courses<'a>(
    write: &WorkspaceWrite<'_, '_>,
    current: &Value,
    (term_id, picked_in): (&str, Option<i32>),
    ids: impl IntoIterator<Item = &'a str>,
) -> Result<Vec<CatalogPlacement>, DataError> {
    let offerings = catalog_offerings(write, ids)?;
    if let Some(year) = picked_in {
        let year = u16::try_from(year).map_err(|_| "academic year is invalid")?;
        let years = write.catalog_years(year)?;
        if let Some(gone) = offerings.iter().find(|offering| !serves(&years, offering)) {
            let code = string(gone, "code").unwrap_or_default();
            return Err(DataError::InvalidInput(format!(
                "{code} is a class of a timetable since replaced: pick it again from the new one."
            )));
        }
    }
    check_new_classes(write, current, term_id, &offerings)?;
    plan_catalog_courses(write, current, term_id, offerings)
}

/// Takes the draft of `course_id` out of the year of `term_id` and plans
/// `offering_id` in that of `to_term_id`, both or neither. Another class takes
/// the note along, after its own if it has one. Another class of the same year keeps
/// the draft's state; another year takes only a candidate along, and anything
/// else starts there as a new draft of its quarter does (`PlanState::new_in`),
/// so a class sat in on this year is a plan in a later one.
pub(super) fn replace_catalog_plan(
    write: &WorkspaceWrite<'_, '_>,
    current: &Value,
    (course_id, term_id): (&str, &str),
    (offering_id, to_term_id): (&str, &str),
) -> Result<(), DataError> {
    let note = note_of(write, current, course_id)?;
    let removed = remove_course_plans_from_term(write, current, &[course_id.into()], term_id)?;
    let offerings = catalog_offerings(write, [offering_id])?;
    let class = plan_catalog_courses(write, current, to_term_id, offerings)?
        .into_iter()
        .next()
        .ok_or("the catalog offering was not planned")?
        .course_id;
    let year = validate_term(to_term_id)?.year;
    let same_year = validate_term(term_id)?.year == year;
    let carried = removed
        .first()
        .map(PlanState::of)
        .filter(|state| same_year || *state == PlanState::Candidate);
    if let Some(state) = carried {
        let plans = write.rows("plan_items")?;
        let plans = plans.iter().filter(|row| row["offeringId"] == offering_id);
        mark_year_plans(write, plans, year, state)?;
    }
    if class != course_id {
        if let Some(carried) = note.as_str().filter(|note| !note.is_empty()) {
            let own = note_of(write, current, &class)?;
            let merged = match own.as_str().filter(|own| !own.is_empty()) {
                // Only the same note is one: a note that contains the
                // other's words may still say otherwise.
                Some(own) if own == carried => None,
                Some(own) => Some(format!("{own}\n{carried}")),
                None => Some(carried.to_owned()),
            };
            if let Some(merged) = merged {
                set_note(write, current, &class, merged.into())?;
            }
        }
        // The class it left keeps no note of its own once nothing plans it.
        forget_unplaced_notes(write, current, &[course_id.into()], &removed)?;
    }
    Ok(())
}

/// Makes a trial draft of the year of `term_id`, planned from an earlier
/// year's offering, a draft of `offering_id`, its own class of that year
/// (`takes_over_trial`), keeping its state and note (`replace_catalog_plan`).
/// The plan is checked again here by the year plan's own rule: a draft gone,
/// changed since, or a class that no longer takes it over is left as it is
/// for them to look at, and the rest of the edit goes on.
pub(super) fn adopt_trial_plan(
    write: &WorkspaceWrite<'_, '_>,
    current: &Value,
    term_id: &str,
    AdoptedDraft { course_id, offering_id }: AdoptedDraft,
) -> Result<(), DataError> {
    let year = validate_term(term_id)?.year;
    let rows = plan_rows(current);
    let drafts: Vec<_> = rows
        .of_year(year)
        .filter(|draft| draft.course_id == course_id)
        .collect();
    let (Some(first), Some(course), Some(class)) = (
        drafts.iter().min_by_key(|draft| draft.term.quarter),
        visible_by_id(current, "courses", &course_id),
        write.catalog_row(&offering_id)?,
    ) else {
        return Ok(());
    };
    let trial = first
        .offering
        .is_some_and(|from| i32::from(from.year()) < year);
    let quarters = drafts.iter().map(|draft| draft.term.quarter).collect();
    let draft_term = first.term_id;
    if !trial || !takes_over_trial(current, course, &quarters, draft_term, &class) {
        return Ok(());
    }
    replace_catalog_plan(write, current, (&course_id, draft_term), (&offering_id, draft_term))
}

/// The academic year an offering belongs to (its catalog's, else the year it
/// is planned in) and the course it is planned as.
fn offering_course(
    write: &WorkspaceWrite<'_, '_>,
    offering: &Value,
    plan_year: i32,
) -> Result<(i32, String), DataError> {
    let year = offering
        .get("year")
        .and_then(Value::as_i64)
        .unwrap_or(i64::from(plan_year));
    let year = i32::try_from(year).map_err(|_| "academic year is invalid")?;
    Ok((year, write.offering_course_id(year, string(offering, "id")?)?))
}

/// Refuses what a search does not offer to add (`add_refusal`): a course
/// passed or awaiting its grade, and a second class of one subject, in one
/// add or beside one planned. Another class replaces a planned one: a Replace
/// is held to `check_replacement` instead, and an adopted trial to the year
/// plan's own rule (`takes_over_trial`).
pub(crate) fn check_new_classes(
    write: &WorkspaceWrite<'_, '_>,
    current: &Value,
    term_id: &str,
    offerings: &[Value],
) -> Result<(), DataError> {
    match add_refusal(current, &write.subject_index()?, term_id, offerings)? {
        Some(message) => Err(DataError::InvalidInput(message)),
        None => Ok(()),
    }
}

/// Refuses a Replace the plan cannot take (`move_refusal`) before anything
/// is taken off: a class the year it goes to plans already, or a second
/// class of one subject there.
pub(super) fn check_replacement(
    write: &WorkspaceWrite<'_, '_>,
    current: &Value,
    from: (&str, &str),
    (offering_id, to_term_id): (&str, &str),
) -> Result<(), DataError> {
    let offerings = catalog_offerings(write, [offering_id])?;
    let offering = offerings
        .first()
        .ok_or("the catalog offering was not found")?;
    let subjects = write.subject_index()?;
    match move_refusal(current, &subjects, from, (offering, to_term_id))? {
        Some(message) => Err(DataError::InvalidInput(message)),
        None => Ok(()),
    }
}

/// Plans the offerings beside whatever is on the timetable: an add takes
/// nothing else off it.
pub(crate) fn plan_catalog_courses(
    write: &WorkspaceWrite<'_, '_>,
    current: &Value,
    term_id: &str,
    offerings: Vec<Value>,
) -> Result<Vec<CatalogPlacement>, DataError> {
    let plan_year = validate_term(term_id)?.year;
    let teaching_periods = app_rules::workspace::periods::teaching_periods(current)?;
    for offering in &offerings {
        for plan_term in catalog_plan_terms(offering, term_id) {
            validate_term(&plan_term)?;
            let eligibility = catalog_course_eligibility(current, &plan_term, offering);
            if let Some(message) = ineligibility_message(offering, eligibility) {
                return Err(DataError::InvalidInput(message));
            }
        }
    }
    let language = ContentLanguage::of(current);
    // Work with persisted plan rows so a later Undo keeps the record's own
    // identity and revision even when its course is projected to another id.
    let mut descriptions = write.rows("manual_courses")?;
    let mut plans = write.rows("plan_items")?;
    let mut placements = Vec::new();
    for offering in offerings {
        let offering_id = string(&offering, "id")?;
        let (year, course_id) = offering_course(write, &offering, plan_year)?;
        let plan_terms = catalog_plan_terms(&offering, term_id);
        // The quarter the course opens in: the one on screen when it is
        // taught there.
        let home = plan_terms
            .iter()
            .find(|term| *term == term_id)
            .or(plan_terms.first())
            .map_or(term_id, String::as_str);
        let descriptor = app_rules::merge::drafts::description(&descriptions, offering_id);
        let draft = match descriptor {
            Some(previous) => {
                let mut refreshed = previous.clone();
                refreshed["meetings"] = catalog_meetings(&offering, &teaching_periods)?;
                if refreshed["meetings"] != previous["meetings"] {
                    write.put("manual_courses", refreshed, revision(previous))?
                } else {
                    refreshed
                }
            }
            None => {
                let id = format!("catalog-description:{year}:{offering_id}");
                let row =
                    planned_catalog_course(&offering, &id, home, language, &teaching_periods)?;
                write.put("manual_courses", row, Some(0))?
            }
        };
        descriptions.retain(|row| row["id"] != draft["id"]);
        descriptions.push(draft);
        for plan_term in plan_terms {
            let existing = plans.iter().find(|row| {
                is_live(row) && row["termId"] == plan_term && row["offeringId"] == offering_id
            });
            let plan_id = match existing {
                Some(row) => string(row, "id")?.to_owned(),
                None => format!("catalog-plan:{plan_term}:{offering_id}"),
            };
            if existing.is_none() {
                let state = PlanState::new_in(current, &plan_term).stored();
                let row = match plans.iter().find(|row| row["id"] == plan_id) {
                    Some(removed) => {
                        let mut revived = removed.clone();
                        revived["courseId"] = json!(course_id);
                        revived["state"] = json!(state);
                        write.put("plan_items", revived, revision(removed))?
                    }
                    None => write.put(
                        "plan_items",
                        json!({"id":plan_id,"kind":"plan-item","termId":plan_term,
                            "courseId":course_id,"offeringId":offering_id,"state":state}),
                        Some(0),
                    )?,
                };
                plans.retain(|row| row["id"] != plan_id);
                plans.push(row);
            }
            placements.push(CatalogPlacement {
                course_id: course_id.clone(),
                plan_id,
                term_id: plan_term,
            });
        }
    }
    Ok(placements)
}

/// Delete every observed draft named by this action, including copies from
/// another device. Their own IDs and revisions are retained for sync.
/// Answers the rows as deleted.
pub(crate) fn remove_catalog_plans<'a>(
    write: &WorkspaceWrite<'_, '_>,
    plans: impl IntoIterator<Item = &'a Value>,
) -> Result<Vec<Value>, DataError> {
    let mut removed = Vec::new();
    for plan in plans {
        if is_live(plan) {
            removed.push(tombstone_plan(write, plan)?);
        }
    }
    Ok(removed)
}

fn tombstone_plan(write: &WorkspaceWrite<'_, '_>, plan: &Value) -> Result<Value, DataError> {
    write
        .delete("plan_items", string(plan, "id")?, revision(plan))?
        .ok_or_else(|| DataError::storage("the catalog plan was not found"))
}
