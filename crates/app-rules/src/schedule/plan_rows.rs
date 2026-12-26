//! The plan's drafts as the planner's rules read them: each live
//! `planItems` row parsed once into its course, quarter, offering and state.
//! A row missing what a draft needs is named with its problem and left out,
//! and the rest of the plan reads on.
use crate::schedule::course_scope::PlanState;
use crate::school::syllabus::valid_offering;
use crate::workspace::dates::{quarter_index, Term};
use crate::workspace::records::{array, text_or_empty as text, visible};
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeSet;
#[cfg(feature = "ts")]
use ts_rs::TS;

/// A school offering number: nine digits, the first four its academic year.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct OfferingId<'a>(&'a str);

impl<'a> OfferingId<'a> {
    pub fn parse(id: &'a str) -> Option<Self> {
        valid_offering(id).then_some(Self(id))
    }

    /// The academic year it was published for.
    pub fn year(self) -> u16 {
        // Nine ASCII digits: the first four always parse.
        self.0
            .get(..4)
            .and_then(|year| year.parse().ok())
            .unwrap_or_default()
    }

    pub fn as_str(self) -> &'a str {
        self.0
    }
}

/// A live draft of the plan in one quarter.
#[derive(Clone, Copy, Debug)]
pub struct Draft<'a> {
    pub course_id: &'a str,
    pub term_id: &'a str,
    pub term: Term,
    /// The school offering it was planned from; none for a course made by
    /// hand.
    pub offering: Option<OfferingId<'a>>,
    pub state: PlanState,
}

/// A plan row the planner could not read, by its id.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct UnreadablePlan {
    pub id: String,
    pub problem: PlanRowProblem,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub enum PlanRowProblem {
    /// It names no course.
    NoCourse,
    /// Its quarter is none of `YYYY-1Q` to `YYYY-4Q`.
    BadTerm,
    /// It names an offering that is no offering number: not a course the
    /// person made, which names none.
    BadOffering,
}

/// The live drafts in plan order, and the rows that could not be read.
pub struct PlanRows<'a> {
    pub drafts: Vec<Draft<'a>>,
    pub unreadable: Vec<UnreadablePlan>,
}

pub fn plan_rows(workspace: &Value) -> PlanRows<'_> {
    let mut rows = PlanRows {
        drafts: Vec::new(),
        unreadable: Vec::new(),
    };
    for row in array(workspace, "planItems")
        .iter()
        .filter(|row| visible(row))
    {
        let (id, course_id, term_id) =
            (text(row, "id"), text(row, "courseId"), text(row, "termId"));
        let offering_id = text(row, "offeringId");
        let offering = OfferingId::parse(offering_id);
        let problem = match Term::parse(term_id) {
            _ if course_id.is_empty() => PlanRowProblem::NoCourse,
            Err(_) => PlanRowProblem::BadTerm,
            Ok(_) if offering.is_none() && !offering_id.is_empty() => PlanRowProblem::BadOffering,
            Ok(term) => {
                rows.drafts.push(Draft {
                    course_id,
                    term_id,
                    term,
                    offering,
                    state: PlanState::of(row),
                });
                continue;
            }
        };
        rows.unreadable
            .push(UnreadablePlan { id: id.to_owned(), problem });
    }
    rows
}

impl<'a> PlanRows<'a> {
    /// The drafts of the academic year `year`.
    pub fn of_year(&self, year: i32) -> impl Iterator<Item = &Draft<'a>> {
        self.drafts
            .iter()
            .filter(move |draft| draft.term.year == year)
    }
}

/// The quarters (1 to 4) a catalog offering is held in.
pub fn offering_quarters(offering: &Value) -> BTreeSet<u8> {
    quarter_numbers(offering).collect()
}

/// The first quarter (1 to 4) a catalog offering is held in: a course over
/// several quarters goes by it.
pub fn first_quarter(offering: &Value) -> Option<u8> {
    quarter_numbers(offering).min()
}

fn quarter_numbers(offering: &Value) -> impl Iterator<Item = u8> + '_ {
    array(offering, "quarters")
        .iter()
        .filter_map(|quarter| quarter_index(quarter.as_str()?))
        .filter_map(|index| u8::try_from(index + 1).ok())
}
