//! A year's plan as the planner weighs it, in two reads: what each quarter
//! adds up to and how its trial drafts stand (`year_plan`, always on screen),
//! and the clashes as choices
//! with where each draft can move (`year_choices`), which weighs every other
//! year of study and is read only while the clash list or a draft's panel
//! is open.
use crate::error::RuleError;
use crate::finder::catalog::FinderCatalog;
use crate::finder::clash::{FinderClash, Timetable};
use crate::finder::contracts::FinderRowView;
use crate::finder::personal::{meet_together, recommendation, weekly, FinderPersonal};
use crate::finder::subject_plan::{sets_aside, MoveCheck};
use crate::finder::Recommendation;
use crate::merge::catalog::catalog_plan_terms;
use crate::rooms::Rooms;
use crate::schedule::alternation;
use crate::schedule::course_scope::{plan_states, PlanState};
use crate::schedule::credits::{planned_credits, PlannedClass};
use crate::schedule::occurrence::{clash, planning_week, Occurrence};
use crate::schedule::plan_rows::{
    offering_quarters, plan_rows, OfferingId, PlanRows, UnreadablePlan,
};
use crate::workspace::academic_profile::degree_years;
use crate::workspace::changes::WorkspaceChange;
use crate::workspace::dates::Term;
use crate::workspace::records::{array, text_or_empty as text, visible_by_id};
use crate::workspace::study_profile::{
    catalog_course_eligibility, CourseEligibilityStatus, PlannedTerm,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;
#[cfg(feature = "ts")]
use ts_rs::TS;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[cfg_attr(feature = "operations", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct YearPlanRequest {
    /// The quarter on screen; every quarter of its year is read, this one
    /// first.
    pub term: String,
}

/// What a year's quarters add up to, and the years it is planned among.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct YearPlan {
    /// 1Q to 4Q.
    pub quarters: Vec<QuarterPlan>,
    /// The courses attended without registering in the year, each once
    /// however many quarters it meets in: the quarters' `attending` count it
    /// in each of them.
    pub attending: u32,
    /// The year's wellness practical classes when there is an odd number of
    /// them: any two make a credit, and the one left over earns nothing.
    pub unpaired: Vec<PlannedClass>,
    /// The years of study a course can be planned into, this one among them,
    /// none already over.
    pub years: Vec<i32>,
    /// The year's drafts checked against its own syllabus, by course id:
    /// those planned from an earlier year's before their quarter's own was
    /// published, and this year's classes the school has moved to other
    /// quarters or dropped since they were planned.
    pub trials: BTreeMap<String, TrialDraft>,
    /// The year's drafts that choosing sets other classes aside for, by
    /// course id: the other classes of its course chosen in the year
    /// (`chosen_beside`), which become candidates.
    pub sets_aside: BTreeMap<String, Vec<String>>,
    /// Plan rows the planner could not read; the rest of the plan reads on
    /// without them.
    pub unreadable: Vec<UnreadablePlan>,
    pub reads: Vec<WorkspaceChange>,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub seq: u64,
}

/// A draft planned from an earlier year's syllabus. It keeps the times it was
/// planned with until the person changes it; once its quarter's own syllabus
/// is published, `check` says how the two compare.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct TrialDraft {
    /// Its quarter, the first for a course over several.
    pub term_id: String,
    /// The year whose syllabus it was planned from.
    pub source_year: u16,
    /// Planned from an earlier year's syllabus; else a class of the year
    /// itself that the syllabus has moved or dropped since.
    pub from_earlier_year: bool,
    pub check: TrialCheck,
    /// `check` disagrees with the draft: it keeps a mark until the person
    /// changes it (`TrialCheck::needs_change`).
    pub needs_change: bool,
}

#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum TrialCheck {
    /// Its quarter's own syllabus is not published yet.
    Unpublished,
    /// Its own class, the one class of its code, meets in the same quarters
    /// at the same times and the person may take it: the draft becomes a
    /// draft of it as it is, with the others that match (`same_class`).
    Matches {
        #[cfg_attr(feature = "ts", ts(type = "FinderCourse"))]
        class: Arc<Value>,
    },
    /// Its class meets in other quarters or at other times now.
    Changed {
        #[cfg_attr(feature = "ts", ts(type = "FinderCourse"))]
        class: Arc<Value>,
    },
    /// Its class is on the year's plan already, as a draft of its own: taking
    /// it would make the two one and give that draft this one's state, so the
    /// person removes one of them.
    Planned {
        #[cfg_attr(feature = "ts", ts(type = "FinderCourse"))]
        class: Arc<Value>,
    },
    /// Its class cannot be told for sure: several classes share its code,
    /// it was planned without a weekly time, or the person may not take the
    /// one that matches. The person chooses one (`YearChoices::moves`).
    Unclear,
    /// Its class is not offered, but others of the subject are: the draft's
    /// `YearChoices::moves` lists them.
    ClassGone,
    /// The year offers no class of the subject.
    NotOffered,
}

/// A year's clashes as choices, and where each of its drafts can go.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct YearChoices {
    pub groups: Vec<ClashGroup>,
    /// Every draft of the year by course id, and where Move puts it.
    pub moves: BTreeMap<String, PlanMove>,
    pub reads: Vec<WorkspaceChange>,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub seq: u64,
}

/// What a quarter's plan adds up to: a subject counts its credits once a
/// year, in equal parts in each quarter it meets in, a wellness practical's
/// class only once paired, and a class attended without registering nothing
/// (`schedule::credits::planned_credits`).
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct QuarterPlan {
    pub term_id: String,
    /// Of the courses chosen: registered, or drafts that are chosen.
    pub credits: f64,
    /// What the candidates would add.
    pub candidate_credits: f64,
    pub candidates: u32,
    /// Classes attended without registering this quarter.
    pub attending: u32,
}

/// The courses and events that meet at once, with every slot they do so in.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct ClashGroup {
    pub slots: Vec<ClashSlot>,
    pub members: Vec<ClashMember>,
    /// Pairs of courses no choice of classes keeps apart in this year.
    pub inseparable: Vec<[String; 2]>,
}

/// A draft and the quarters it can move to: the same quarter of the other
/// years of study still ahead.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct PlanMove {
    pub draft_term: String,
    pub offering_id: String,
    /// Earliest first.
    pub targets: Vec<MoveTarget>,
    /// Its other classes this year, and what each would still clash with.
    pub classes: Vec<FinderRowView>,
}

#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct MoveTarget {
    pub term_id: String,
    /// What it would clash with there, each with its quarter. None when the
    /// catalog no longer has the offering, so its times are unknown.
    pub clashes: Option<Vec<FinderClash>>,
}

#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct ClashSlot {
    pub term_id: String,
    pub day: u8,
    pub start_time: String,
    pub end_time: String,
}

#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct ClashMember {
    /// None for a weekly event of the person's own.
    pub course_id: Option<String>,
    pub offering_id: Option<String>,
    pub title: String,
    pub code: String,
    pub recommended: Option<Recommendation>,
    /// The quarter its draft can be taken out of or changed in; None for a
    /// course the school placed. Its other classes and the years it can move
    /// to are its `YearChoices::moves`.
    pub draft_term: Option<String>,
}

pub fn year_plan(
    workspace: &Value,
    catalog: &FinderCatalog,
    request: &YearPlanRequest,
) -> Result<YearPlan, RuleError> {
    let year = Term::parse(&request.term)?.year;
    let credits = planned_credits(workspace, year);
    let rows = plan_rows(workspace);
    Ok(YearPlan {
        quarters: credits
            .quarters
            .iter()
            .zip(Term::year_terms(year))
            .map(|(planned, term_id)| QuarterPlan {
                term_id,
                credits: planned.chosen,
                candidate_credits: planned.candidate,
                candidates: planned.candidates,
                attending: planned.attending,
            })
            .collect(),
        attending: credits.attending,
        unpaired: credits.unpaired,
        years: study_years(workspace, year).collect(),
        trials: trials(workspace, &rows, catalog, year),
        sets_aside: sets_aside(workspace, &catalog.subjects, &rows, year),
        unreadable: rows.unreadable,
        reads: crate::finder::FINDER_READS.to_vec(),
        seq: 0,
    })
}

impl TrialCheck {
    /// Its quarter's own syllabus disagrees with it: the person changes it.
    pub fn needs_change(&self) -> bool {
        !matches!(self, Self::Unpublished | Self::Matches { .. })
    }
}

/// The year's drafts planned from an earlier year's syllabus, each checked
/// against its quarter's own once that is published. Only its own code names
/// its class: another class of the subject at the same time is one the
/// person may choose, never one taken for them.
pub(crate) fn trials(
    workspace: &Value,
    rows: &PlanRows<'_>,
    catalog: &FinderCatalog,
    year: i32,
) -> BTreeMap<String, TrialDraft> {
    let mut drafts: Vec<_> = rows.of_year(year).collect();
    drafts.sort_by_key(|draft| draft.term.quarter);
    let mut quarters = HashMap::<&str, BTreeSet<u8>>::new();
    for draft in &drafts {
        quarters
            .entry(draft.course_id)
            .or_default()
            .insert(draft.term.quarter);
    }
    let mut found = BTreeMap::new();
    for draft in drafts {
        let course_id = draft.course_id;
        let Some(offering) = draft.offering else {
            continue;
        };
        let source_year = offering.year();
        let earlier = i32::from(source_year) < year;
        if i32::from(source_year) > year || found.contains_key(course_id) {
            continue;
        }
        let (Some(course), Some(planned)) =
            (visible_by_id(workspace, "courses", course_id), quarters.get(course_id))
        else {
            continue;
        };
        let code = text(course, "code");
        let classes = catalog.classes(code);
        let gone = || {
            if classes.is_empty() {
                TrialCheck::NotOffered
            } else {
                TrialCheck::ClassGone
            }
        };
        let check = if !catalog.publishes(year, draft.term.quarter) || code.is_empty() {
            if !earlier {
                continue;
            }
            TrialCheck::Unpublished
        } else if !earlier {
            // A class of the year follows its syllabus's times and credits;
            // one moved to other quarters, or dropped, is the person's to
            // change.
            match catalog.offering(offering.as_str()) {
                Some(class) if offering_quarters(&class.course) == *planned => continue,
                Some(class) => TrialCheck::Changed { class: Arc::clone(&class.course) },
                None => gone(),
            }
        } else {
            let mut own = classes
                .iter()
                .map(|class| &class.course)
                .filter(|class| class["year"].as_i64() == Some(i64::from(year)))
                .filter(|class| text(class, "code") == code);
            match (own.next(), own.next()) {
                (Some(class), None) if planned_beside(rows, course_id, year, class) => {
                    TrialCheck::Planned { class: Arc::clone(class) }
                }
                (Some(class), None) if same_class(course, planned, class) => {
                    if takes_over_trial(workspace, course, planned, draft.term_id, class) {
                        TrialCheck::Matches { class: Arc::clone(class) }
                    } else {
                        TrialCheck::Unclear
                    }
                }
                (Some(_), None) if draft_slots(course).is_empty() => TrialCheck::Unclear,
                (Some(class), None) => TrialCheck::Changed { class: Arc::clone(class) },
                (Some(_), Some(_)) => TrialCheck::Unclear,
                (None, _) => gone(),
            }
        };
        found.insert(
            course_id.to_owned(),
            TrialDraft {
                term_id: draft.term_id.to_owned(),
                source_year,
                from_earlier_year: earlier,
                needs_change: check.needs_change(),
                check,
            },
        );
    }
    found
}

/// Whether `class` takes over a trial draft of `course`, planned in
/// `quarters` of its year from `draft_term` on: a class of that year, its
/// own as it was planned (`same_class`), not on the year's plan as a draft
/// of its own already (`planned_beside`), that the person may take in every
/// quarter it would be planned in. The year plan offers it by this, and the
/// adopting edit checks it again by this alone.
pub fn takes_over_trial(
    workspace: &Value,
    course: &Value,
    quarters: &BTreeSet<u8>,
    draft_term: &str,
    class: &Value,
) -> bool {
    let Ok(term) = Term::parse(draft_term) else {
        return false;
    };
    let rows = plan_rows(workspace);
    class["year"].as_i64() == Some(i64::from(term.year))
        && same_class(course, quarters, class)
        && !planned_beside(&rows, text(course, "id"), term.year, class)
        && catalog_plan_terms(class, draft_term).iter().all(|term| {
            catalog_course_eligibility(workspace, term, class).status
                != CourseEligibilityStatus::Ineligible
        })
}

/// Whether `year` plans `class` already, as a draft other than
/// `course_id`'s.
fn planned_beside(rows: &PlanRows<'_>, course_id: &str, year: i32, class: &Value) -> bool {
    rows.of_year(year).any(|draft| {
        draft.course_id != course_id && draft.offering.is_some_and(|id| class["id"] == id.as_str())
    })
}

/// Whether `class` is a trial draft's own class as it was planned: its code,
/// in the quarters (1 to 4) the draft is planned in, at the draft's weekly
/// slots, the draft having some.
fn same_class(course: &Value, quarters: &BTreeSet<u8>, class: &Value) -> bool {
    let slots = draft_slots(course);
    !slots.is_empty()
        && text(class, "code") == text(course, "code")
        && offering_quarters(class) == *quarters
        && class_slots(class) == slots
}

/// A draft's weekly slots as it was planned: day, first and last period.
fn draft_slots(course: &Value) -> BTreeSet<(u64, u64, u64)> {
    array(course, "meetings")
        .iter()
        .flat_map(|meeting| {
            let periods = array(meeting, "periods");
            let first = periods.first().and_then(Value::as_u64);
            let last = periods.last().and_then(Value::as_u64);
            array(meeting, "days")
                .iter()
                .filter_map(move |day| Some((day.as_u64()?, first?, last?)))
        })
        .collect()
}

/// An offering's weekly slots as `draft_slots` reads a draft's.
fn class_slots(offering: &Value) -> BTreeSet<(u64, u64, u64)> {
    weekly(offering)
        .filter_map(|slot| {
            let periods = array(slot, "periods");
            Some((slot["day"].as_u64()?, periods.first()?.as_u64()?, periods.last()?.as_u64()?))
        })
        .collect()
}

pub fn year_choices(
    workspace: &Value,
    catalog: &FinderCatalog,
    personal: &FinderPersonal,
    request: &YearPlanRequest,
) -> Result<YearChoices, RuleError> {
    let year = Term::parse(&request.term)?.year;
    let moves = moves(workspace, catalog, personal, &request.term)?;
    let mut terms: Vec<_> = Term::year_terms(year).collect();
    terms.sort_by_key(|term| *term != request.term);
    // The same courses often clash twice a week and in two quarters: one
    // choice settles all of it.
    let mut found: Vec<(BTreeMap<String, Occurrence>, Vec<ClashSlot>)> = Vec::new();
    for term in &terms {
        for day in planning_week(workspace, &Rooms::default(), term)?.days {
            for blocks in overlapping(day.blocks)? {
                let slot = ClashSlot {
                    term_id: term.clone(),
                    day: day.day,
                    start_time: blocks[0].start_time.clone(),
                    end_time: blocks.iter().map(ends).max().unwrap_or_default().into(),
                };
                let members: BTreeMap<_, _> = blocks
                    .into_iter()
                    .map(|block| {
                        let key = block.course_id.clone().unwrap_or_else(|| block.id.clone());
                        (key, block)
                    })
                    .collect();
                if members.len() < 2 || members.values().all(|b| b.course_id.is_none()) {
                    continue;
                }
                match found
                    .iter_mut()
                    .find(|(known, _)| known.keys().eq(members.keys()))
                {
                    Some((_, slots)) => slots.push(slot),
                    None => found.push((members, vec![slot])),
                }
            }
        }
    }
    let groups = found
        .into_iter()
        .map(|(members, slots)| {
            let term = &slots[0].term_id;
            let drafts = plan_states(workspace, term);
            let members: Vec<_> = members
                .into_values()
                .map(|block| member(workspace, personal, &drafts, term, block))
                .collect();
            let choices: Vec<_> = members
                .iter()
                // 演習 and 実験 meet in turns: sharing a slot need not be a clash.
                .filter(|member| !alternation::is_half(&member.code))
                .filter_map(|member| {
                    let offering = member.offering_id.as_deref()?;
                    let own = catalog.offering(offering)?;
                    let others = member
                        .draft_term
                        .as_ref()
                        .and(member.course_id.as_ref())
                        .and_then(|id| moves.get(id))
                        .map_or(&[][..], |planned| &planned.classes)
                        .iter()
                        .map(|row| row.course.as_ref());
                    let all: Vec<_> = std::iter::once(own.course.as_ref()).chain(others).collect();
                    Some((member, all))
                })
                .collect();
            let mut inseparable = Vec::new();
            for (index, (left, classes)) in choices.iter().enumerate() {
                for (right, others) in &choices[index + 1..] {
                    // Two classes of one course: only one is needed.
                    let same = catalog.same_subject(&left.code, &right.code);
                    let always = classes
                        .iter()
                        .all(|class| others.iter().all(|other| meet_together(class, other)));
                    if let (false, true, Some(left), Some(right)) =
                        (same, always, &left.course_id, &right.course_id)
                    {
                        inseparable.push([left.clone(), right.clone()]);
                    }
                }
            }
            ClashGroup { slots, members, inseparable }
        })
        .collect();
    Ok(YearChoices {
        groups,
        moves,
        reads: crate::finder::FINDER_READS.to_vec(),
        seq: 0,
    })
}

/// The years a draft can move to: from the current one to the last year of
/// a four-year degree from admission, or two years past the draft's own
/// when the admission year is unknown.
fn study_years(workspace: &Value, draft_year: i32) -> std::ops::RangeInclusive<i32> {
    let now = Term::parse(text(workspace, "currentTerm")).map_or(draft_year, |term| term.year);
    let last = degree_years(workspace).map_or(draft_year + 2, |years| *years.end());
    now.min(draft_year)..=last.max(draft_year + 1)
}

/// The year's drafts, each from the quarter on screen when it is planned
/// there, with the quarters it can move to and what it would meet in each.
fn moves(
    workspace: &Value,
    catalog: &FinderCatalog,
    personal: &FinderPersonal,
    term: &str,
) -> Result<BTreeMap<String, PlanMove>, RuleError> {
    let year = Term::parse(term)?.year;
    let rows = plan_rows(workspace);
    let mut drafts: Vec<_> = rows.of_year(year).collect();
    drafts.sort_by_key(|draft| draft.term_id != term);
    if drafts.is_empty() {
        return Ok(BTreeMap::new());
    }
    let today = text(workspace, "currentTerm");
    let years: Vec<i32> = study_years(workspace, year)
        .filter(|y| *y != year)
        .collect();
    // One timetable per year, read from its first quarter: it answers for
    // every quarter of that year.
    let first_quarters: Vec<String> = years.iter().map(|y| format!("{y}-1Q")).collect();
    let tables = years
        .iter()
        .zip(&first_quarters)
        .map(|(year, term)| Ok((*year, Timetable::new(workspace, term)?)))
        .collect::<Result<BTreeMap<_, _>, RuleError>>()?;
    // Who may take a course is read once per quarter, for every draft.
    let mut eligibility = HashMap::new();
    let mut moves = BTreeMap::new();
    for draft in drafts {
        let course_id = draft.course_id;
        let Some(offering_id) = draft.offering.map(OfferingId::as_str) else {
            continue;
        };
        if moves.contains_key(course_id) {
            continue;
        }
        let offering = catalog.offering(offering_id).map(|c| c.course.as_ref());
        // A class the catalog no longer lists (its year's own syllabus came
        // out without it) keeps its code and credits on the plan: the moves
        // are checked by those, and the subject's other classes are still the
        // way out.
        let class = offering.cloned().unwrap_or_else(|| {
            let course = visible_by_id(workspace, "courses", course_id);
            json!({
                "id": offering_id,
                "code": course.map_or("", |course| text(course, "code")),
                "credits": course.map(|course| &course["creditSplit"]),
            })
        });
        let (draft_term, quarter) = (draft.term_id, draft.term.quarter);
        let targets = tables
            .iter()
            .zip(&first_quarters)
            .map(|((to_year, table), own)| (to_year, format!("{to_year}-{quarter}Q"), table, own))
            // Quarters already over are not planned any more.
            .filter(|(_, target, _, _)| today.is_empty() || target.as_str() >= today)
            .filter(|(_, target, _, _)| {
                offering.is_none_or(|offering| {
                    let planned = eligibility
                        .entry(target.clone())
                        .or_insert_with(|| PlannedTerm::new(workspace, target));
                    planned.eligibility(offering).status != CourseEligibilityStatus::Ineligible
                })
            })
            .filter(|(to_year, _, _, _)| {
                MoveCheck::new(workspace, &rows, &catalog.subjects, (course_id, year), **to_year)
                    .refusal(&class)
                    .is_none()
            })
            .map(|(_, term_id, table, own)| {
                let clashes = offering.map(|offering| {
                    let mut found = table.clashes(offering);
                    for clash in &mut found {
                        clash.term_id.get_or_insert_with(|| own.clone());
                    }
                    found
                });
                MoveTarget { term_id, clashes }
            })
            .collect();
        moves.insert(
            course_id.to_owned(),
            PlanMove {
                draft_term: draft_term.to_owned(),
                offering_id: offering_id.to_owned(),
                targets,
                classes: other_classes(
                    workspace,
                    &rows,
                    catalog,
                    personal,
                    (course_id, year),
                    text(&class, "code"),
                    offering_id,
                ),
            },
        );
    }
    Ok(moves)
}

/// When a block ends on its own day.
fn ends(block: &Occurrence) -> &str {
    if block.end_time <= block.start_time {
        "24:00"
    } else {
        &block.end_time
    }
}

/// A day's blocks, those that clash with each other together, as the
/// timetable marks them (`clash`).
fn overlapping(blocks: Vec<Occurrence>) -> Result<Vec<Vec<Occurrence>>, RuleError> {
    let mut groups = Vec::<Vec<Occurrence>>::new();
    for block in blocks {
        let mut joined = Vec::new();
        for index in (0..groups.len()).rev() {
            let mut meets = false;
            for other in &groups[index] {
                meets = meets || clash(other, &block)?;
            }
            if meets {
                joined.splice(0..0, groups.remove(index));
            }
        }
        joined.push(block);
        groups.push(joined);
    }
    Ok(groups)
}

fn member(
    workspace: &Value,
    personal: &FinderPersonal,
    drafts: &HashMap<&str, PlanState>,
    term: &str,
    block: Occurrence,
) -> ClashMember {
    let course = block
        .course_id
        .as_deref()
        .and_then(|id| visible_by_id(workspace, "courses", id));
    let code = course.map_or("", |course| text(course, "code"));
    let offering = course.and_then(|course| course["offeringId"].as_str());
    let draft = block
        .course_id
        .as_deref()
        .filter(|id| drafts.contains_key(id));
    ClashMember {
        draft_term: draft.map(|_| term.to_owned()),
        offering_id: offering.map(str::to_owned),
        title: block.title,
        code: code.to_owned(),
        recommended: recommendation(&personal.recommended, code).cloned(),
        course_id: block.course_id,
    }
}

/// The other classes of a draft's course a person may take and move onto,
/// fewest clashes first. The class it would replace leaves the timetable, so
/// it is no clash.
fn other_classes(
    workspace: &Value,
    rows: &PlanRows<'_>,
    catalog: &FinderCatalog,
    personal: &FinderPersonal,
    (course_id, year): (&str, i32),
    code: &str,
    offering: &str,
) -> Vec<FinderRowView> {
    if code.is_empty() {
        return Vec::new();
    }
    let candidates: Vec<_> = catalog
        .classes(code)
        .into_iter()
        .filter(|class| text(&class.course, "id") != offering)
        .collect();
    if candidates.is_empty() {
        return Vec::new();
    }
    let check = MoveCheck::new(workspace, rows, &catalog.subjects, (course_id, year), year);
    let mut classes = personal.allowed_rows(
        candidates
            .into_iter()
            .filter(|class| check.refusal(&class.course).is_none()),
    );
    for row in &mut classes {
        row.clashes
            .retain(|clash| clash.course_id.as_deref() != Some(course_id));
    }
    classes.sort_by_key(|row| row.clashes.len());
    classes
}
