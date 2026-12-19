use super::*;
use app_rules::merge::catalog::{catalog_meetings, catalog_plan_terms, planned_catalog_course};
use app_rules::text::locale::ContentLanguage;
use app_rules::workspace::records::string;
use app_rules::workspace::study_profile::{catalog_course_eligibility, ineligibility_message};

#[derive(Clone)]
pub(crate) struct CatalogAddReceipt {
    term_id: String,
    offering_ids: Vec<String>,
    /// The plan rows it added or brought back.
    added: Vec<Value>,
    #[cfg(feature = "agent")]
    pub(crate) placements: Vec<CatalogPlacement>,
}

#[cfg(feature = "agent")]
#[derive(Clone)]
pub(crate) struct CatalogPlacement {
    pub(crate) course_id: String,
    pub(crate) plan_id: String,
    pub(crate) term_id: String,
}

pub(super) fn add_catalog_courses(
    write: &WorkspaceWrite<'_, '_>,
    current: &Value,
    term_id: &str,
    offerings: Vec<Value>,
) -> Result<CatalogAddReceipt, DataError> {
    let offerings = offerings
        .iter()
        .map(|submitted| {
            let id = string(submitted, "id")?;
            write.catalog_row(id)?.ok_or_else(|| {
                DataError::InvalidInput(format!("catalog offering {id} is no longer available"))
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    plan_catalog_courses(write, current, term_id, offerings)
}

/// Plans the offerings beside whatever is on the timetable: an add takes
/// nothing else off it.
pub(crate) fn plan_catalog_courses(
    write: &WorkspaceWrite<'_, '_>,
    current: &Value,
    term_id: &str,
    offerings: Vec<Value>,
) -> Result<CatalogAddReceipt, DataError> {
    validate_term(term_id)?;
    let teaching_periods = app_rules::workspace::periods::teaching_periods(current)?;
    for offering in &offerings {
        for plan_term in catalog_plan_terms(offering, term_id) {
            let eligibility = catalog_course_eligibility(current, &plan_term, offering);
            if let Some(message) = ineligibility_message(offering, eligibility) {
                return Err(DataError::InvalidInput(message));
            }
        }
    }
    let language = ContentLanguage::of(current);
    let plan_year = &term_id[..4];
    let mut offering_ids = offerings
        .iter()
        .map(|offering| string(offering, "id").map(str::to_string))
        .collect::<Result<Vec<_>, _>>()?;
    offering_ids.sort();
    offering_ids.dedup();
    // Work with persisted plan rows so receipt checks keep the record's own
    // identity and revision even when its course is projected to another id.
    let mut descriptions = write.rows("manual_courses")?;
    let mut plans = write.rows("plan_items")?;
    let mut added = Vec::new();
    #[cfg(feature = "agent")]
    let mut placements = Vec::new();
    for offering in offerings {
        let offering_id = string(&offering, "id")?;
        let year = offering
            .get("year")
            .and_then(Value::as_i64)
            .or_else(|| plan_year.parse().ok())
            .ok_or_else(|| "catalog offering is missing academic year".to_string())?;
        let course_id = write.offering_course_id(
            i32::try_from(year).map_err(|_| "academic year is invalid")?,
            offering_id,
        )?;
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
                    planned_catalog_course(&offering, &id, term_id, language, &teaching_periods)?;
                write.put("manual_courses", row, Some(0))?
            }
        };
        descriptions.retain(|row| row["id"] != draft["id"]);
        descriptions.push(draft);
        for plan_term in catalog_plan_terms(&offering, term_id) {
            let existing = plans.iter().find(|row| {
                is_live(row) && row["termId"] == plan_term && row["offeringId"] == offering_id
            });
            let plan_id = match existing {
                Some(row) => string(row, "id")?.to_owned(),
                None => format!("catalog-plan:{plan_term}:{offering_id}"),
            };
            if existing.is_none() {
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
            #[cfg(feature = "agent")]
            placements.push(CatalogPlacement {
                course_id: course_id.clone(),
                plan_id,
                term_id: plan_term,
            });
        }
    }
    Ok(CatalogAddReceipt {
        term_id: term_id.into(),
        offering_ids,
        added,
        #[cfg(feature = "agent")]
        placements,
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
    term_id: &str,
    mut offering_ids: Vec<String>,
    receipt: Option<CatalogAddReceipt>,
) -> Result<(), DataError> {
    validate_term(term_id)?;
    offering_ids.sort();
    offering_ids.dedup();
    let receipt = receipt
        .filter(|receipt| receipt.term_id == term_id && receipt.offering_ids == offering_ids)
        .ok_or_else(|| "this add can no longer be undone".to_string())?;
    let plans = write.rows("plan_items")?;
    if !receipt.added.iter().all(|row| plans.contains(row)) {
        return Err("this add can no longer be undone".into());
    }
    remove_catalog_plans(write, &receipt.added).map(|_| ())
}
