//! Planning courses of the catalog.
use super::*;
use app_rules::merge::catalog::{catalog_meetings, catalog_plan_terms, planned_catalog_course};
use app_rules::merge::drafts::description;
use app_rules::workspace::contracts::{Course, Offering, PlanItem, PlanState, SyncMeta};
use app_rules::workspace::periods::{teaching_periods, TeachingPeriod};
use app_rules::workspace::study_profile::{catalog_course_eligibility, ineligibility_message};

/// What an add planned, which its undo takes back.
#[derive(Clone)]
pub(crate) struct CatalogAddReceipt {
    offering_ids: Vec<String>,
    /// The plan rows it added or brought back.
    added: Vec<PlanItem>,
}

impl WorkspaceEdit<'_> {
    /// Plans the offerings beside whatever is on the timetable, each in every
    /// quarter it is taught in: an add takes nothing else off it.
    pub(crate) fn add_catalog_courses(
        &self,
        mut offering_ids: Vec<String>,
    ) -> Result<CatalogAddReceipt, DataError> {
        offering_ids.sort();
        offering_ids.dedup();
        let offerings = offering_ids.iter().map(|id| self.offering(id));
        let offerings: Vec<_> = offerings.collect::<Result<_, _>>()?;
        let teaching_periods = teaching_periods(self.before)?;
        for offering in &offerings {
            self.check_eligibility(offering)?;
        }

        // Work with persisted rows so receipt checks keep the record's own
        // identity and revision even when its course is projected to another id.
        let descriptions = self.write.all::<Course>()?;
        let plans = self.write.all::<PlanItem>()?;
        let mut added = Vec::new();
        for offering in &offerings {
            let terms = catalog_plan_terms(offering);
            let id = &offering.meta.id;
            let first_term = terms.first().ok_or_else(|| {
                DataError::InvalidInput(format!("catalog offering {id} has no quarter"))
            })?;
            let year = validate_term(first_term)?.year;
            let course_id = self.write.offering_course_id(year, id)?;

            self.describe(offering, first_term, &teaching_periods, &descriptions)?;
            for term in &terms {
                added.extend(self.plan(id, &course_id, term, &plans)?);
            }
        }
        Ok(CatalogAddReceipt { offering_ids, added })
    }

    fn offering(&self, id: &str) -> Result<Offering, DataError> {
        self.write.offering(id)?.ok_or_else(|| {
            DataError::InvalidInput(format!("catalog offering {id} is no longer available"))
        })
    }

    fn check_eligibility(&self, offering: &Offering) -> Result<(), DataError> {
        for term in catalog_plan_terms(offering) {
            let eligibility = catalog_course_eligibility(self.before, &term, offering);
            if let Some(message) = ineligibility_message(offering, eligibility) {
                return Err(DataError::InvalidInput(message));
            }
        }
        Ok(())
    }

    /// Keeps what the catalog says of an offering with its plan, for a device
    /// that has no catalog.
    fn describe(
        &self,
        offering: &Offering,
        first_term: &str,
        teaching_periods: &[TeachingPeriod],
        descriptions: &[Course],
    ) -> Result<(), DataError> {
        let id = &offering.meta.id;
        let Some(stored) = description(descriptions, id) else {
            let year = validate_term(first_term)?.year;
            let own_id = format!("catalog-description:{year}:{id}");
            let language = self.before.settings.language();
            let course =
                planned_catalog_course(offering, &own_id, first_term, language, teaching_periods)?;
            self.write.save_read(&course, Some(0))?;
            return Ok(());
        };
        let mut course = stored.clone();
        course.term_id = first_term.to_owned();
        course.meetings = catalog_meetings(offering, teaching_periods)?;
        if course != *stored {
            self.write.save_read(&course, Some(stored.meta.rev))?;
        }
        Ok(())
    }

    /// Plans an offering in one quarter, and returns the row unless it was
    /// planned there already. A plan removed before is brought back.
    fn plan(
        &self,
        offering_id: &str,
        course_id: &str,
        term: &str,
        plans: &[PlanItem],
    ) -> Result<Option<PlanItem>, DataError> {
        let of_offering = |plan: &PlanItem| plan.offering_id.as_deref() == Some(offering_id);
        let mut live = plans.iter().filter(|plan| !plan.is_deleted());
        if live.any(|plan| plan.term_id == term && of_offering(plan)) {
            return Ok(None);
        }

        let id = format!("catalog-plan:{term}:{offering_id}");
        let removed = plans.iter().find(|plan| plan.meta.id == id);
        let mut plan = removed.cloned().unwrap_or_else(|| PlanItem {
            meta: SyncMeta { id, ..SyncMeta::default() },
            kind: "plan-item".into(),
            term_id: term.to_owned(),
            offering_id: Some(offering_id.to_owned()),
            course_id: None,
            state: PlanState::Planned.into(),
        });
        plan.course_id = Some(course_id.to_owned());
        let rev = removed.map_or(0, |removed| removed.meta.rev);
        Ok(Some(self.write.save_read(&plan, Some(rev))?))
    }

    /// Delete every observed draft named by this action, including copies from
    /// another device. Their own IDs and revisions are retained for sync.
    pub(crate) fn remove_catalog_plans<'a>(
        &self,
        plans: impl IntoIterator<Item = &'a PlanItem>,
    ) -> Result<usize, DataError> {
        let mut removed = 0;
        for plan in plans.into_iter().filter(|plan| !plan.is_deleted()) {
            let SyncMeta { id, rev, .. } = &plan.meta;
            self.write
                .delete::<PlanItem>(id, Some(*rev))?
                .ok_or_else(|| DataError::storage("the catalog plan was not found"))?;
            removed += 1;
        }
        Ok(removed)
    }

    /// Reverses the last `AddCatalogCourses` of this session, provided its
    /// affected plans still match the add's result.
    pub(super) fn undo_catalog_courses(
        &self,
        mut offering_ids: Vec<String>,
        receipt: Option<CatalogAddReceipt>,
    ) -> Result<(), DataError> {
        offering_ids.sort();
        offering_ids.dedup();
        let receipt = receipt
            .filter(|receipt| receipt.offering_ids == offering_ids)
            .ok_or("this add can no longer be undone")?;
        let plans = self.write.all::<PlanItem>()?;
        if !receipt.added.iter().all(|row| plans.contains(row)) {
            return Err("this add can no longer be undone".into());
        }
        self.remove_catalog_plans(&receipt.added)?;
        Ok(())
    }
}
