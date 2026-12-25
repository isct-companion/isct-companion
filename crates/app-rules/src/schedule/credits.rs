//! Credits: an offering's, a term's declared ones, a term's earned ones and
//! a year's planned ones.
use crate::error::RuleError;
use crate::schedule::course_scope::{plan_states, PlanState};
use crate::schedule::grades::{grade_terms, passed};
use crate::schedule::occurrence::scheduled_courses;
use crate::school::subjects::{half_credit_class, without_class};
use crate::school::syllabus::course_code_key;
use crate::workspace::dates::Term;
use crate::workspace::records::text;
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
#[cfg(feature = "ts")]
use ts_rs::TS;

pub(crate) fn declared_term_credits(rows: &[Value], term: &str) -> Result<Option<f64>, RuleError> {
    let term = Term::parse(term)?;
    let year = term.year.to_string();
    let declared: Vec<_> = rows
        .iter()
        .filter(|row| {
            row.get("deletedAt").is_none_or(Value::is_null)
                && row.get("missingSince").is_none_or(Value::is_null)
                && row["quarters"].as_array().is_some_and(|q| {
                    q.iter()
                        .any(|v| v.as_u64() == Some(u64::from(term.quarter)))
                })
                && text(row, "kind") == Some("declared")
                && text(row, "offeringId").is_some_and(|id| id.starts_with(&year))
        })
        .collect();
    if declared.is_empty() {
        return Ok(None);
    }
    let total = declared.iter().fold(0.0, |sum, row| {
        let quarters = row
            .get("quarters")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        if quarters
            .iter()
            .any(|value| value.as_u64() == Some(u64::from(term.quarter)))
            && !quarters.is_empty()
        {
            sum + row
                .get("effectiveCredits")
                .and_then(Value::as_f64)
                .unwrap_or(0.0)
                / quarters.len() as f64
        } else {
            sum
        }
    });
    Ok(Some((total * 100.0).round() / 100.0))
}

/// Published results are the historical credit ledger. Quarter spans share
/// the effective total, as they do on the current declaration page.
pub(crate) fn earned_credits_by_term(rows: &[Value]) -> std::collections::BTreeMap<String, f64> {
    let mut totals = std::collections::BTreeMap::new();
    for row in rows.iter().filter(|r| {
        r.get("deletedAt").is_none_or(Value::is_null)
            && r.get("missingSince").is_none_or(Value::is_null)
    }) {
        let terms = grade_terms(row);
        if terms.is_empty() {
            continue;
        }
        // Pending/unknown results do not establish an earned-credit ledger.
        let Some(passed) = passed(row) else {
            continue;
        };
        let credits = row["effectiveCredits"].as_f64().or_else(|| {
            let raw = text(row, "credits")?;
            raw.trim()
                .trim_matches(['[', ']'])
                .split('-')
                .map(|part| part.trim().parse::<f64>())
                .collect::<Result<Vec<_>, _>>()
                .ok()
                .map(|parts| parts.iter().sum())
        });
        let Some(credits) = credits.filter(|v| v.is_finite() && *v >= 0.0) else {
            continue;
        };
        for term in &terms {
            *totals.entry(term.clone()).or_insert(0.0) += if passed {
                credits / terms.len() as f64
            } else {
                0.0
            };
        }
    }
    for total in totals.values_mut() {
        *total = (*total * 100.0).round() / 100.0;
    }
    totals
}

pub(crate) fn total_credits(course: &Value) -> f64 {
    ["lecture", "exercise", "lab"]
        .iter()
        .map(|key| {
            course
                .pointer(&format!("/credits/{key}"))
                .and_then(Value::as_f64)
                .unwrap_or(0.)
        })
        .sum()
}

/// What one quarter's planned courses add up to.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct PlannedCredits {
    /// Of the courses chosen: registered, or drafts that are chosen.
    pub chosen: f64,
    /// What choosing the candidates would add.
    pub candidate: f64,
    pub candidates: u32,
    /// Classes attended without registering this quarter, which earn
    /// nothing.
    pub attending: u32,
}

/// A year's planned credits, and the practicals that do not pair.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct YearCredits {
    /// 1Q to 4Q.
    pub quarters: [PlannedCredits; 4],
    /// The courses attended without registering in the year, each once
    /// however many quarters it meets in.
    pub attending: u32,
    /// The year's chosen wellness practical classes when there is an odd
    /// number of them, in quarter order; empty when they pair.
    pub unpaired: Vec<PlannedClass>,
}

/// A class planned in one quarter.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct PlannedClass {
    pub course_id: String,
    pub title: String,
    pub term_id: String,
}

/// One subject's classes in a year.
#[derive(Clone, Copy, Debug, Default)]
struct Subject {
    credits: f64,
    /// Its classes are halves of a wellness practical.
    half: bool,
    chosen: u32,
    candidates: u32,
}

impl Subject {
    /// What `classes` of its classes earn: its credits once, and for the
    /// wellness practicals a credit for each pair, none for a half left over.
    fn earned(self, classes: u32) -> f64 {
        match classes {
            0 => 0.0,
            _ if self.half => self.credits * f64::from(classes / 2),
            _ => self.credits,
        }
    }
}

/// Every wellness practical shares one subject, whatever its name.
const PRACTICALS: &str = "wellness practicals";

/// A year's planned credits, 1Q to 4Q.
///
/// The school grades a subject once, so its classes earn its credits once
/// however many quarters they meet in, and those quarters share them
/// equally, as they share a course that spans them. A wellness practical's
/// class is half a credit (`half_credit_class`): any two of a year make a
/// credit, whatever their names, and one left over earns nothing. A
/// candidate adds what choosing it would: nothing for a subject already
/// chosen, the credit for the class that completes a pair. A class attended
/// without registering earns nothing. A registered course counts as chosen,
/// whatever a draft of it says (`plan_states`).
pub(crate) fn planned_credits(workspace: &Value, year: i32) -> YearCredits {
    struct Meeting {
        quarter: usize,
        subject: String,
        class: PlannedClass,
        credits: f64,
        half: bool,
        state: PlanState,
    }
    let mut meetings = Vec::new();
    for (quarter, term) in Term::year_terms(year).enumerate() {
        let states = plan_states(workspace, &term);
        for course in scheduled_courses(workspace, &term) {
            let id = course.meta.id.as_str();
            let code = Some(course.code.as_str()).filter(|code| !code.trim().is_empty());
            let split = &course.credit_split;
            let half = code.is_some_and(|code| {
                half_credit_class(code, split.lecture, split.exercise, split.lab)
            });
            meetings.push(Meeting {
                quarter,
                subject: match code {
                    _ if half => PRACTICALS.to_owned(),
                    Some(code) => course_code_key(without_class(code)),
                    None => id.to_owned(),
                },
                class: PlannedClass {
                    course_id: id.to_owned(),
                    title: course.title.clone(),
                    term_id: term.clone(),
                },
                credits: course.credits,
                half,
                state: states.get(id).copied().unwrap_or_default(),
            });
        }
    }
    let mut subjects = BTreeMap::<&str, Subject>::new();
    for meeting in &meetings {
        let subject = subjects.entry(meeting.subject.as_str()).or_default();
        subject.credits = subject.credits.max(meeting.credits);
        subject.half |= meeting.half;
        match meeting.state {
            PlanState::Planned => subject.chosen += 1,
            PlanState::Candidate => subject.candidates += 1,
            PlanState::Attending => {}
        }
    }
    let mut found = YearCredits::default();
    for meeting in &meetings {
        let (Some(subject), Some(quarter)) =
            (subjects.get(meeting.subject.as_str()), found.quarters.get_mut(meeting.quarter))
        else {
            continue;
        };
        match meeting.state {
            PlanState::Planned => {
                quarter.chosen += subject.earned(subject.chosen) / f64::from(subject.chosen);
            }
            PlanState::Candidate => {
                quarter.candidates += 1;
                let added = subject.earned(subject.chosen + subject.candidates)
                    - subject.earned(subject.chosen);
                quarter.candidate += added / f64::from(subject.candidates);
            }
            PlanState::Attending => quarter.attending += 1,
        }
    }
    for quarter in &mut found.quarters {
        quarter.chosen = (quarter.chosen * 100.0).round() / 100.0;
        quarter.candidate = (quarter.candidate * 100.0).round() / 100.0;
    }
    let attended: BTreeSet<_> = meetings
        .iter()
        .filter(|meeting| meeting.state == PlanState::Attending)
        .map(|meeting| meeting.class.course_id.as_str())
        .collect();
    found.attending = u32::try_from(attended.len()).unwrap_or(u32::MAX);
    if subjects
        .get(PRACTICALS)
        .is_some_and(|practicals| practicals.chosen % 2 == 1)
    {
        found.unpaired = meetings
            .into_iter()
            .filter(|meeting| meeting.half && meeting.state == PlanState::Planned)
            .map(|meeting| meeting.class)
            .collect();
    }
    found
}
