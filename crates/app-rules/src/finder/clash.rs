//! What an added course would clash with. The planner's own weekly blocks
//! answer (`planning_week`), so the finder names exactly the classes the
//! timetable then shows beside it.
use crate::error::RuleError;
use crate::finder::personal::weekly;
use crate::merge::catalog::catalog_plan_terms;
use crate::rooms::Rooms;
use crate::schedule::alternation::takes_turns;
use crate::schedule::occurrence::{planning_week, Occurrence, PlanningWeek};
use crate::workspace::contracts::Course;
use crate::workspace::dates::Term;
use crate::workspace::periods::{clock_for_periods, teaching_periods, TeachingPeriod};
use crate::workspace::records::{array, text_or_empty as text};
use serde::{Deserialize, Serialize};
use serde_json::Value;
#[cfg(feature = "ts")]
use ts_rs::TS;

/// One thing on the timetable at the same time as a course.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct FinderClash {
    /// None for a weekly event of the person's own.
    pub course_id: Option<String>,
    pub title: String,
    /// The quarter it clashes in, when that is not the one on screen.
    pub term_id: Option<String>,
    /// It is a candidate: the two overlap, but it is not chosen yet.
    #[serde(default)]
    pub candidate: bool,
}

/// The weekly timetable of the quarter on screen and of the rest of its
/// year, where a course added now may be planned too.
pub(crate) struct Timetable<'a> {
    term: &'a str,
    on_screen: PlanningWeek,
    others: Vec<(String, PlanningWeek)>,
    teaching: Vec<TeachingPeriod>,
}

impl<'a> Timetable<'a> {
    pub(crate) fn new(workspace: &Value, term: &'a str) -> Result<Self, RuleError> {
        // Clashes need no room names.
        let week = |term: &str| planning_week(workspace, &Rooms::default(), term);
        Ok(Self {
            term,
            on_screen: week(term)?,
            others: Term::year_terms(Term::parse(term)?.year)
                .filter(|other| other != term)
                .map(|other| Ok((other.clone(), week(&other)?)))
                .collect::<Result<_, RuleError>>()?,
            teaching: teaching_periods(workspace)?,
        })
    }

    /// The quarters an add plans this offering into when the one on screen is
    /// not among them; empty when it is.
    pub(crate) fn elsewhere(&self, offering: &Value) -> Vec<String> {
        let planned = catalog_plan_terms(offering, self.term);
        if planned.iter().any(|term| term == self.term) {
            Vec::new()
        } else {
            planned
        }
    }

    /// Whether this offering is on the timetable an add would put it on: the
    /// quarter on screen, or every quarter it is taught in when that is not
    /// one of them.
    pub(crate) fn has(&self, offering: &Value) -> bool {
        let holds = |week: &PlanningWeek| {
            week.courses
                .iter()
                .any(|course| same_offering(course, offering))
        };
        let elsewhere = self.elsewhere(offering);
        if elsewhere.is_empty() {
            return holds(&self.on_screen);
        }
        elsewhere.iter().all(|planned| {
            self.others
                .iter()
                .any(|(term, week)| term == planned && holds(week))
        })
    }

    /// What it would clash with in every quarter it would be planned into,
    /// each named once: courses before the person's own events, the quarter on
    /// screen first.
    pub(crate) fn clashes(&self, offering: &Value) -> Vec<FinderClash> {
        let classes: Vec<_> = weekly(offering)
            .filter_map(|class| {
                let period = |index: usize| {
                    let period = array(class, "periods").get(index)?.as_u64()?;
                    u8::try_from(period).ok()
                };
                let clock = clock_for_periods(&self.teaching, [period(0)?, period(1)?]).ok()?;
                Some((class["day"].as_u64()?, clock))
            })
            .collect();
        let mut found = Vec::<FinderClash>::new();
        if classes.is_empty() {
            return found;
        }
        let planned = catalog_plan_terms(offering, self.term);
        let others = self
            .others
            .iter()
            .filter(|(term, _)| planned.contains(term))
            .map(|(term, week)| (Some(term), week));
        let on_screen = planned
            .iter()
            .any(|term| term == self.term)
            .then_some((None, &self.on_screen));
        for (term, week) in on_screen.into_iter().chain(others) {
            for (day, (start, end)) in &classes {
                let blocks = week.days.iter().filter(|row| u64::from(row.day) == *day);
                for block in blocks.flat_map(|row| &row.blocks) {
                    if block.start_time.as_str() < *end
                        && *start < block.end_time.as_str()
                        && !takes_turns(block, text(offering, "code"))
                        && !is_offering(week, block, offering)
                        && !found.iter().any(|clash| {
                            clash.course_id == block.course_id && clash.title == block.title
                        })
                    {
                        found.push(FinderClash {
                            course_id: block.course_id.clone(),
                            title: block.title.clone(),
                            term_id: term.cloned(),
                            candidate: block.candidate == Some(true),
                        });
                    }
                }
            }
        }
        found.sort_by_key(|clash| (clash.candidate, clash.course_id.is_none()));
        found
    }
}

fn is_offering(week: &PlanningWeek, block: &Occurrence, offering: &Value) -> bool {
    block.course_id.as_deref().is_some_and(|id| {
        week.courses
            .iter()
            .any(|course| course.meta.id == id && same_offering(course, offering))
    })
}

fn same_offering(placed: &Course, offering: &Value) -> bool {
    match placed.offering_id.as_deref() {
        Some(id) => offering["id"] == id,
        None => !placed.code.is_empty() && placed.code == text(offering, "code"),
    }
}
