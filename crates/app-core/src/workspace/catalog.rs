use super::*;
use app_rules::{
    merge::catalog::{catalog_meetings, catalog_plan_terms, planned_catalog_course},
    text::locale::ContentLanguage,
    workspace::{
        records::string,
        study_profile::{catalog_course_eligibility, ineligibility_message},
    },
};

#[derive(Clone)]
pub(crate) struct CatalogAddReceipt {
    offering_ids: Vec<String>,
    /// The plan rows it added or brought back.
    added: Vec<Value>,
}

/// Plans the offerings beside whatever is on the timetable, each in every
/// quarter it is taught in: an add takes nothing else off it.
pub(crate) fn add_catalog_courses(
    write: &WorkspaceWrite<'_, '_>,
    current: &Value,
    mut offering_ids: Vec<String>,
) -> Result<CatalogAddReceipt, DataError> {
    offering_ids.sort();
    offering_ids.dedup();
    let offerings = offering_ids
        .iter()
        .map(|id| {
            write.catalog_row(id)?.ok_or_else(|| {
                DataError::InvalidInput(format!("catalog offering {id} is no longer available"))
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let teaching_periods = app_rules::workspace::periods::teaching_periods(current)?;
    for offering in &offerings {
        for plan_term in catalog_plan_terms(offering) {
            let eligibility = catalog_course_eligibility(current, &plan_term, offering);
            if let Some(message) = ineligibility_message(offering, eligibility) {
                return Err(DataError::InvalidInput(message));
            }
        }
    }
    let language = ContentLanguage::of(current);
    // Work with persisted plan rows so receipt checks keep the record's own
    // identity and revision even when its course is projected to another id.
    let mut descriptions = write.rows("manual_courses")?;
    let mut plans = write.rows("plan_items")?;
    let mut added = Vec::new();
    for offering in offerings {
        let offering_id = string(&offering, "id")?;
        let plan_terms = catalog_plan_terms(&offering);
        let first_term = plan_terms.first().ok_or_else(|| {
            DataError::InvalidInput(format!("catalog offering {offering_id} has no quarter"))
        })?;
        let plan_year = validate_term(first_term)?.year;
        let course_id = write.offering_course_id(plan_year, offering_id)?;
        let descriptor = app_rules::merge::drafts::description(&descriptions, offering_id);
        let draft = match descriptor {
            Some(previous) => {
                let mut refreshed = previous.clone();
                refreshed["termId"] = json!(first_term);
                refreshed["meetings"] = catalog_meetings(&offering, &teaching_periods)?;
                if refreshed != *previous {
                    write.put("manual_courses", refreshed, revision(previous))?
                } else {
                    refreshed
                }
            }
            None => {
                let id = format!("catalog-description:{plan_year}:{offering_id}");
                let row = planned_catalog_course(
                    &offering,
                    &id,
                    first_term,
                    language,
                    &teaching_periods,
                )?;
                write.put("manual_courses", row, Some(0))?
            }
        };
        descriptions.retain(|row| row["id"] != draft["id"]);
        descriptions.push(draft);
        for plan_term in plan_terms {
            let planned = plans.iter().any(|row| {
                is_live(row) && row["termId"] == plan_term && row["offeringId"] == offering_id
            });
            if !planned {
                let plan_id = format!("catalog-plan:{plan_term}:{offering_id}");
                let row = match plans.iter().find(|row| row["id"] == plan_id) {
                    Some(removed) => {
                        let mut revived = removed.clone();
                        revived["courseId"] = json!(course_id);
                        write.put("plan_items", revived, revision(removed))?
                    }
                    None => write.put(
                        "plan_items",
                        json!({"id":plan_id,"kind":"plan-item","termId":plan_term,
                            "courseId":course_id,"offeringId":offering_id,"state":"planned"}),
                        Some(0),
                    )?,
                };
                plans.retain(|row| row["id"] != plan_id);
                plans.push(row.clone());
                added.push(row);
            }
        }
    }
    Ok(CatalogAddReceipt {
        offering_ids,
        added,
    })
}

/// Delete every observed draft named by this action, including copies from
/// another device. Their own IDs and revisions are retained for sync.
pub(crate) fn remove_catalog_plans<'a>(
    write: &WorkspaceWrite<'_, '_>,
    plans: impl IntoIterator<Item = &'a Value>,
) -> Result<usize, DataError> {
    let mut removed = 0;
    for plan in plans {
        if is_live(plan) {
            tombstone_plan(write, plan)?;
            removed += 1;
        }
    }
    Ok(removed)
}

fn tombstone_plan(write: &WorkspaceWrite<'_, '_>, plan: &Value) -> Result<Value, DataError> {
    write
        .delete("plan_items", string(plan, "id")?, revision(plan))?
        .ok_or_else(|| DataError::storage("the catalog plan was not found"))
}

/// Reverses the last `AddCatalogCourses` of this session, provided its
/// affected plans still match the add's result.
pub(super) fn undo_catalog_courses(
    write: &WorkspaceWrite<'_, '_>,
    mut offering_ids: Vec<String>,
    receipt: Option<CatalogAddReceipt>,
) -> Result<(), DataError> {
    offering_ids.sort();
    offering_ids.dedup();
    let receipt = receipt
        .filter(|receipt| receipt.offering_ids == offering_ids)
        .ok_or_else(|| "this add can no longer be undone".to_string())?;
    let plans = write.rows("plan_items")?;
    if !receipt.added.iter().all(|row| plans.contains(row)) {
        return Err("this add can no longer be undone".into());
    }
    remove_catalog_plans(write, &receipt.added).map(|_| ())
}
