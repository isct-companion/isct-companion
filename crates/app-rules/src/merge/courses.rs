//! The person's courses as the LMS, the catalog and their own records make
//! them together.
use crate::error::RuleError;
use crate::merge::catalog::{
    catalog_instructor_names, catalog_meetings, meetings_from_grid, planned_catalog_course,
};
use crate::merge::drafts::project_courses;
use crate::schedule::lms_placements;
use crate::school::syllabus::lms_course_code;
use crate::text::locale::{pick, ContentLanguage};
use crate::workspace::contracts::{Course, Membership};
use crate::workspace::periods::{teaching_periods, TeachingPeriod};
use crate::workspace::records::{array, normalize_optional_nulls, text_or_empty as text};
use crate::workspace::rows::{self, Row};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};

pub struct Sources<'a> {
    /// The settings and the academic profile, the person's own courses, and the
    /// memberships that hide an LMS quarter.
    pub workspace: Value,
    /// Every saved course record, catalog descriptions among them.
    pub descriptions: &'a [Value],
    pub plans: &'a [Value],
    pub lms_courses: &'a [Value],
    /// The course each LMS course is, in order: several may be one course, and
    /// which of them names it must not change from one merge to the next.
    pub lms_links: BTreeMap<u64, String>,
    pub catalog: &'a HashMap<String, Value>,
}

/// The merged courses, and the memberships and terms their LMS quarters imply.
#[derive(Default)]
pub struct Merged {
    pub courses: Vec<Placed<Course>>,
    pub memberships: Vec<Placed<Membership>>,
    pub terms: Vec<Placed<CourseTerm>>,
}

/// A row and its place among the rows of its kind.
pub struct Placed<T> {
    pub order: String,
    pub row: T,
}

/// A quarter the LMS puts a course on.
pub struct CourseTerm {
    pub course_id: String,
    pub term: String,
}

/// Merges the courses. The school timetable is built first; draft
/// descriptions then supply courses or quarters that have only a personal
/// plan.
pub fn merged(sources: Sources<'_>) -> Result<Merged, RuleError> {
    let Sources {
        mut workspace,
        descriptions,
        plans,
        lms_courses,
        mut lms_links,
        catalog,
    } = sources;
    let mut user_courses: HashSet<String> = array(&workspace, "courses")
        .iter()
        .map(|row| text(row, "id").to_string())
        .collect();
    let mut pushed = Vec::new();
    let teaching = teaching_periods(&workspace)?;
    let lms_terms = project_lms_timetable(
        &mut workspace,
        catalog,
        lms_courses,
        &user_courses,
        &teaching,
        (&mut lms_links, &mut pushed),
    )?;
    user_courses.extend(project_courses(
        &mut workspace,
        descriptions,
        plans,
        lms_terms,
        catalog,
        &teaching,
    )?);
    for (lms_id, id) in &lms_links {
        if let Some(course) = workspace["courses"]
            .as_array_mut()
            .into_iter()
            .flatten()
            .find(|course| text(course, "id") == id)
        {
            if course["sourceKey"].is_null() {
                course["sourceKey"] = format!("lms:default:course:{lms_id}").into();
            }
            if course["lmsCourseId"]
                .as_u64()
                .is_none_or(|current| *lms_id > current)
            {
                course["lmsCourseId"] = json!(lms_id);
            }
        }
    }
    // Every quarter uses the same cached bilingual metadata. Display language
    // is a read projection, never a mutation of the school's canonical title.
    for course in workspace["courses"].as_array_mut().into_iter().flatten() {
        if course["source"]["provider"] == "manual" {
            continue;
        }
        if let Some(offering) = catalog.get(text(course, "offeringId")) {
            if !user_courses.contains(text(course, "id")) {
                if text(course, "code").is_empty() {
                    if let Some(code) = offering["code"].as_str().filter(|code| !code.is_empty()) {
                        course["code"] = code.into();
                    }
                }
                if let Some(language) = offering["instructionLanguage"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                {
                    course["instructionLanguage"] = language.into();
                }
                if ["lecture", "exercise", "lab"]
                    .iter()
                    .all(|key| offering["credits"][key].is_number())
                {
                    course["creditSplit"] = offering["credits"].clone();
                    course["credits"] = json!(["lecture", "exercise", "lab"]
                        .iter()
                        .filter_map(|key| offering["credits"][key].as_f64())
                        .sum::<f64>());
                }
            }
            course["names"]["instructor"] = catalog_instructor_names(offering);
            if offering["title"].is_object() {
                let mut names = course["names"]["title"]
                    .as_object()
                    .cloned()
                    .unwrap_or_default();
                for (language, title) in offering["title"].as_object().into_iter().flatten() {
                    names.insert(language.clone(), title.clone());
                }
                course["names"]["title"] = Value::Object(names);
            }
        }
        if let Some(lms) = lms_courses
            .iter()
            .find(|l| l["lmsId"] == course["lmsCourseId"] && l["lmsId"].is_number())
        {
            for language in ["ja", "en"] {
                if course["names"]["title"][language]
                    .as_str()
                    .is_none_or(str::is_empty)
                {
                    if let Some(title) = lms["title"][language].as_str().filter(|s| !s.is_empty()) {
                        course["names"]["title"][language] = title.into();
                    }
                }
            }
        }
        if course["names"].is_object() && course["names"]["instructor"].is_null() {
            course["names"]["instructor"] = json!({});
        }
    }

    let origin: HashMap<&str, &str> = pushed
        .iter()
        .filter_map(|pushed| match pushed {
            Pushed::Course(lms, id) => Some((id.as_str(), lms.as_str())),
            _ => None,
        })
        .collect();
    let mut merged = Merged::default();
    for course in array(&workspace, "courses") {
        let id = text(course, "id");
        let order = if user_courses.contains(id) {
            format!("1:{id}")
        } else {
            format!("2:{}", origin.get(id).copied().unwrap_or(id))
        };
        let row = typed(course)?;
        merged.courses.push(Placed { order, row });
    }
    for (index, pushed) in pushed.iter().enumerate() {
        let place = |lms: &str| format!("{lms}\u{0}{index:08}");
        match pushed {
            Pushed::Membership(lms, membership) => merged.memberships.push(Placed {
                order: place(lms),
                row: typed(membership)?,
            }),
            Pushed::Term(lms, term, id) => merged.terms.push(Placed {
                order: place(lms),
                row: CourseTerm {
                    course_id: id.clone(),
                    term: term.clone(),
                },
            }),
            Pushed::Course(..) => {}
        }
    }
    Ok(merged)
}

fn typed<T: Row>(row: &Value) -> Result<T, RuleError> {
    let mut row = row.clone();
    normalize_optional_nulls(&mut row);
    rows::read(&row)
}

/// One output of the merge, with the LMS row it came from.
enum Pushed {
    Course(String, String),
    Membership(String, Value),
    Term(String, String, String),
}

/// Project cached LMS quarter grids without rewriting user records.
fn project_lms_timetable(
    workspace: &mut Value,
    offerings: &HashMap<String, Value>,
    lms_courses: &[Value],
    user_courses: &HashSet<String>,
    teaching: &[TeachingPeriod],
    (links, pushed): (&mut BTreeMap<u64, String>, &mut Vec<Pushed>),
) -> Result<HashSet<(String, String)>, RuleError> {
    let mut lms_terms = HashSet::new();
    for lms in lms_courses
        .iter()
        .filter(|row| row["hidden"].as_bool() != Some(true))
    {
        let (Some(lms_id), Some(year)) = (lms["lmsId"].as_u64(), lms["year"].as_i64()) else {
            continue;
        };
        let offering_id = text(lms, "offeringId");
        let catalog = offerings
            .get(offering_id)
            .filter(|_| !offering_id.is_empty())
            .cloned();
        let terms = lms_placements::timetable_terms(lms, year);
        let Some(first_term) = terms.first() else {
            continue;
        };
        let id = links.get(&lms_id).cloned().unwrap_or_else(|| {
            if offering_id.len() == 9 && offering_id.bytes().all(|b| b.is_ascii_digit()) {
                format!("{year}-{offering_id}")
            } else {
                format!("{year}-lms-{lms_id}")
            }
        });
        let existing = array(workspace, "courses")
            .iter()
            .position(|c| text(c, "id") == id);
        let mut course = if let Some(index) = existing {
            workspace["courses"][index].clone()
        } else if let Some(offering) = &catalog {
            planned_catalog_course(
                offering,
                &id,
                first_term,
                ContentLanguage::of(workspace),
                teaching,
            )?
        } else {
            json!({"id":id,"kind":"course","termId":first_term,
                "code":lms_course_code(text(lms,"shortname")),
                "title":pick(Some(&lms["title"]), ContentLanguage::Ja).unwrap_or_default(),
                "names":{"title":lms["title"],"instructor":{}},"instructor":"",
                "credits":0,"creditSplit":{"lecture":0,"exercise":0,"lab":0},
                "instructionLanguage":"other","color":"#526e91","meetings":[],"url":lms["url"]})
        };
        if existing.is_none() {
            course["sourceKey"] = lms["sourceKey"].clone();
            course["source"] = json!({"provider":"lms","externalId":lms_id.to_string()});
            for field in ["rev", "updatedAt", "updatedBy"] {
                course[field] = lms[field].clone();
            }
            if !offering_id.is_empty() {
                course["offeringId"] = offering_id.into();
            }
        }
        // The catalog code is often only the base code; the linked LMS
        // shortname retains the school's numeric class suffix.
        let same_offering = !offering_id.is_empty() && text(&course, "offeringId") == offering_id;
        let own_lms_record = course["source"]["provider"] == "lms"
            && text(&course["source"], "externalId") == lms_id.to_string();
        if !user_courses.contains(&id)
            && course["source"]["provider"] != "manual"
            && (same_offering || own_lms_record)
        {
            let code = lms_course_code(text(lms, "shortname"));
            if !code.is_empty() {
                course["code"] = code.into();
            }
        }
        // A user-owned course retains its personal clocks. Cached school
        // clocks update only for quarters successfully captured by LMS.
        if existing.is_none() {
            course["meetings"] = json!([]);
        }
        for term in &terms {
            lms_terms.insert((id.clone(), term.clone()));
            if !user_courses.contains(&id) && course["source"]["provider"] != "manual" {
                if let Some(grid) = lms["timetables"].get(term).filter(|v| v.is_array()) {
                    let metadata = catalog
                        .as_ref()
                        .map(|offering| catalog_meetings(offering, teaching))
                        .transpose()?
                        .unwrap_or_else(|| course["meetings"].clone());
                    let mut meetings = meetings_from_grid(grid, &metadata, teaching)?;
                    for meeting in meetings.as_array_mut().into_iter().flatten() {
                        meeting["termIds"] = json!([term]);
                    }
                    let clocks = course["meetings"]
                        .as_array_mut()
                        .ok_or_else(|| RuleError::corrupt("Missing meetings."))?;
                    clocks.retain(|m| {
                        m["termIds"]
                            .as_array()
                            .is_some_and(|ids| !ids.contains(&json!(term)))
                    });
                    clocks.extend(meetings.as_array().into_iter().flatten().cloned());
                }
            }
            let membership_id = lms_placements::membership_id(lms_id, term);
            // An explicit LMS visibility tombstone has this same membership
            // identity. Catalog drafts have their own records and are absent.
            if !array(workspace, "memberships")
                .iter()
                .any(|row| row["id"] == membership_id)
            {
                let membership = json!({"id":membership_id,"kind":"membership",
                    "courseId":id,"termId":term,"status":"lms-member",
                    "evidence":{"provider":"lms","externalId":lms_id.to_string()},
                    "rev":lms["rev"],"updatedAt":lms["updatedAt"],"updatedBy":"lms"});
                pushed.push(Pushed::Membership(text(lms, "id").to_owned(), membership.clone()));
                workspace["memberships"]
                    .as_array_mut()
                    .ok_or_else(|| RuleError::corrupt("Missing memberships."))?
                    .push(membership);
            }
            if !array(workspace, "terms").contains(&json!(term)) {
                pushed.push(Pushed::Term(text(lms, "id").to_owned(), term.clone(), id.clone()));
                workspace["terms"]
                    .as_array_mut()
                    .ok_or_else(|| RuleError::corrupt("Missing terms."))?
                    .push(json!(term));
            }
        }
        if let Some(index) = existing {
            workspace["courses"][index] = course;
        } else {
            pushed.push(Pushed::Course(text(lms, "id").to_owned(), id.clone()));
            workspace["courses"]
                .as_array_mut()
                .ok_or_else(|| RuleError::corrupt("Missing courses."))?
                .push(course);
        }
        links.insert(lms_id, id);
    }
    Ok(lms_terms)
}

#[cfg(test)]
#[path = "../tests/merge__courses.rs"]
mod tests;
