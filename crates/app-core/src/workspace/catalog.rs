use super::*;
use crate::locale::{pick, ContentLanguage};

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

/// The quarters an offering is planned into when it is added in `term_id`:
/// one running over several (3Q–4Q) goes into each of them when `term_id` is
/// among them, otherwise it stays in `term_id`.
pub(crate) fn catalog_plan_terms(offering: &Value, term_id: &str) -> Vec<String> {
    let quarters = || {
        crate::schedule::array(offering, "quarters")
            .iter()
            .filter_map(Value::as_str)
    };
    match term_id.split_once('-') {
        Some((year, quarter)) if quarters().any(|taught| taught == quarter) => quarters()
            .map(|taught| format!("{year}-{taught}"))
            .collect(),
        _ => vec![term_id.to_owned()],
    }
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
    let teaching_periods = crate::schedule::teaching_periods(current)?;
    for offering in &offerings {
        for plan_term in catalog_plan_terms(offering, term_id) {
            let eligibility =
                crate::study_profile::catalog_course_eligibility(current, &plan_term, offering);
            if let Some(message) =
                crate::study_profile::ineligibility_message(offering, eligibility)
            {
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
        let descriptor = crate::data::catalog_drafts::description(&descriptions, offering_id);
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

/// Meetings from the LMS timetable grid, with the syllabus room of the slot
/// they overlap when known.
pub(crate) fn meetings_from_grid(
    grid: &Value,
    syllabus: &Value,
    teaching_periods: &[crate::schedule::TeachingPeriod],
) -> Result<Value, DataError> {
    let mut meetings = Vec::new();
    for row in grid.as_array().into_iter().flatten() {
        let day = row
            .get("day")
            .and_then(Value::as_u64)
            .ok_or_else(|| "LMS timetable slot is missing its day".to_string())?;
        let bounds = row.get("periods").and_then(Value::as_array);
        let start = bounds
            .and_then(|bounds| bounds.first())
            .and_then(Value::as_u64)
            .ok_or_else(|| "LMS timetable slot is missing its periods".to_string())?;
        let end = bounds
            .and_then(|bounds| bounds.get(1))
            .and_then(Value::as_u64)
            .unwrap_or(start);
        let period = |value: u64| {
            u8::try_from(value)
                .ok()
                .filter(|value| (1..=12).contains(value))
                .ok_or_else(|| DataError::from("LMS timetable periods must be within 1..12"))
        };
        let (from, to) = (period(start)?, period(end)?);
        if from > to {
            return Err("LMS timetable periods are out of order".into());
        }
        let (start_time, end_time) =
            crate::schedule::clock_for_periods(teaching_periods, [from, to])
                .map_err(|error| DataError::from(error.to_string()))?;
        let twin = syllabus.as_array().into_iter().flatten().find(|meeting| {
            meeting
                .get("days")
                .and_then(Value::as_array)
                .is_some_and(|days| days.iter().any(|value| value.as_u64() == Some(day)))
                && crate::schedule::array(meeting, "periods")
                    .iter()
                    .filter_map(Value::as_u64)
                    .any(|period| (start..=end).contains(&period))
        });
        meetings.push(json!({
            "days":[day], "periods":(from..=to).collect::<Vec<_>>(),
            "startTime":start_time, "endTime":end_time,
            "room":twin.and_then(|twin| twin.get("room")).cloned().unwrap_or_else(|| json!(""))
        }));
    }
    Ok(Value::Array(meetings))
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

/// Localized instructor names shared by the catalog description and school course projection.
pub(crate) fn catalog_instructor_names(offering: &Value) -> Value {
    let mut names = serde_json::Map::new();
    for language in ["ja", "en"] {
        let value = offering["instructors"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|name| name[language].as_str())
            .filter(|name| !name.is_empty())
            .collect::<Vec<_>>()
            .join(" / ");
        if !value.is_empty() {
            names.insert(language.into(), value.into());
        }
    }
    Value::Object(names)
}

pub(crate) fn planned_catalog_course(
    offering: &Value,
    course_id: &str,
    term_id: &str,
    language: ContentLanguage,
    teaching_periods: &[crate::schedule::TeachingPeriod],
) -> Result<Value, DataError> {
    let offering_id = string(offering, "id")?;
    let total = crate::course_query::total_credits(offering);
    let instructor = offering
        .get("instructors")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|value| pick(Some(value), language))
        .collect::<Vec<_>>()
        .join(" / ");
    Ok(json!({
        "id":course_id, "kind":"course", "termId":term_id, "offeringId":offering_id,
        "names":{"title":offering.get("title"),"instructor":catalog_instructor_names(offering)},
        "code":offering.get("code").and_then(Value::as_str).unwrap_or_default(),
        "title":pick(offering.get("title"), language).unwrap_or_default(), "instructor":instructor, "credits":total,
        "creditSplit":offering["credits"],
        "instructionLanguage":normalize_language(offering.get("instructionLanguage").and_then(Value::as_str)),
        "color":"#556b8d", "meetings":catalog_meetings(offering, teaching_periods)?,
        "url":offering.get("syllabusUrl"),
        "source":{"provider":"kyomu","externalId":offering_id}
    }))
}

/// The offering's weekly slots, each with its rooms as the syllabus prints
/// them.
pub(crate) fn catalog_meetings(
    offering: &Value,
    teaching_periods: &[crate::schedule::TeachingPeriod],
) -> Result<Value, DataError> {
    let mut meetings = Vec::new();
    for (entry, room) in crate::data::course_rooms::slots(offering) {
        if entry.get("kind").and_then(Value::as_str) != Some("weekly") {
            continue;
        }
        let day = &entry["day"];
        let bounds: [u8; 2] = serde_json::from_value(entry["periods"].clone())?;
        let periods: Vec<_> = (bounds[0]..=bounds[1]).collect();
        let (start_time, end_time) = crate::schedule::clock_for_periods(teaching_periods, bounds)
            .map_err(|error| DataError::from(error.to_string()))?;
        meetings.push(json!({"days":[day],"periods":periods,"startTime":start_time,"endTime":end_time,"room":room}));
    }
    Ok(Value::Array(meetings))
}
