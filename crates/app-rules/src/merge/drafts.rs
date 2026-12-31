//! Personal catalog plans and their offline descriptions. The descriptions
//! are input to draft projection only, even when a school course shares
//! their offering key.
use crate::error::RuleError;
use crate::merge::catalog::{catalog_meetings, planned_catalog_course};
use crate::merge::courses::CourseMerge;
use crate::workspace::contracts::{Course, Meeting, PlanItem, SourceProvider};
use crate::workspace::course_ids::catalog_key;
use crate::workspace::records::text_or_empty as text;
use crate::workspace::rows::Stored;
use serde_json::Value;
use std::collections::HashSet;

pub fn is_description(row: &Value) -> bool {
    row["source"]["provider"] == "kyomu" && row["offeringId"].is_string()
}

/// The description saved for `offering`: the latest one, a live one first.
pub fn description<'a>(rows: &'a [Course], offering: &str) -> Option<&'a Course> {
    let saved = rows.iter();
    saved
        .filter(|row| row.is_description() && row.offering_id.as_deref() == Some(offering))
        .max_by_key(|row| (!row.is_deleted(), &row.meta.updated_at, &row.meta.id))
}

pub fn offering_key(row: &Value) -> Option<String> {
    key_of_offering(row["offeringId"].as_str(), text(row, "termId"))
}

/// The academic year is part of the school's offering number. Catalog-only
/// identifiers use the year of the saved quarter.
fn key_of_offering(offering: Option<&str>, term_id: &str) -> Option<String> {
    let offering = offering.filter(|id| !id.is_empty())?;
    let year_of = |text: &str| text.get(..4)?.parse().ok();
    let year = year_of(offering).or_else(|| year_of(term_id))?;
    Some(catalog_key(year, offering))
}

impl Course {
    /// A catalog course's description, kept with the person's plan of it.
    pub fn is_description(&self) -> bool {
        self.source.provider == SourceProvider::Kyomu && self.offering_id.is_some()
    }

    /// The key every device knows its catalog offering by.
    pub fn offering_key(&self) -> Option<String> {
        key_of_offering(self.offering_id.as_deref(), &self.term_id)
    }
}

impl PlanItem {
    /// The key every device knows the planned offering by.
    pub fn offering_key(&self) -> Option<String> {
        key_of_offering(self.offering_id.as_deref(), &self.term_id)
    }
}

impl CourseMerge<'_> {
    /// Adds the courses or quarters that have an active personal plan. School
    /// placements retain their own time and rooms, including quarters where
    /// LMS listed the course without a fixed schedule or the user hid it.
    pub(super) fn add_plans(&mut self) -> Result<(), RuleError> {
        let enrolled = self.memberships.iter();
        let enrolled = enrolled.filter(|row| !row.is_deleted() && row.enrolled());
        let mut school = self.lms_terms.clone();
        school.extend(enrolled.map(|row| (row.course_id.clone(), row.term_id.clone())));

        // Older devices could save separate records for the same placement.
        // Keep their IDs for sync and project their shared course only once.
        let mut used = HashSet::new();
        for plan in self.plans {
            let (Some(id), Some(offering)) = (&plan.course_id, &plan.offering_id) else {
                continue;
            };
            let term = &plan.term_id;
            if id.is_empty() || offering.is_empty() || !used.insert((id, term)) {
                continue;
            }
            let Some(draft) = self.drafted(plan, id, offering)? else {
                continue;
            };
            let known = self.courses.iter_mut().find(|course| course.meta.id == *id);
            match known {
                Some(course) => {
                    if course.is_own() || school.contains(&(id.clone(), term.clone())) {
                        continue;
                    }
                    let in_term = |meeting: &Meeting| {
                        let terms = meeting.term_ids.iter().flatten();
                        terms.into_iter().any(|known| known == term)
                    };
                    course.meetings.retain(|meeting| !in_term(meeting));
                    course.meetings.extend(draft.meetings);
                }
                None => {
                    self.courses.push(draft);
                    self.personal.insert(id.clone());
                }
            }
        }
        Ok(())
    }

    /// The course a plan puts on its quarter: the description saved with it, at
    /// the catalog's times where it is there, or the catalog's offering. None
    /// for an offering neither has.
    fn drafted(
        &self,
        plan: &PlanItem,
        id: &str,
        offering_id: &str,
    ) -> Result<Option<Course>, RuleError> {
        let offering = self.catalog.get(offering_id);
        let mut draft = match (description(self.descriptions, offering_id), offering) {
            (Some(saved), offering) => {
                let mut course = saved.clone();
                if let Some(offering) = offering {
                    course.meetings = catalog_meetings(offering, &self.teaching)?;
                }
                course
            }
            (None, Some(offering)) => {
                let (language, teaching) = (self.language, &self.teaching);
                let mut course =
                    planned_catalog_course(offering, id, &plan.term_id, language, teaching)?;
                course.meta.clone_from(&plan.meta);
                course
            }
            (None, None) => return Ok(None),
        };
        draft.meta.id = id.to_owned();
        // Older versions deleted the description with one of its plans.
        // Its content is still the offline description of a live plan.
        draft.meta.deleted_at = None;
        for meeting in &mut draft.meetings {
            meeting.term_ids = Some(vec![plan.term_id.clone()]);
        }
        Ok(Some(draft))
    }
}
