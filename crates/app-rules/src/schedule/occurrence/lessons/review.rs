//! The person's changes that wait for them (slotledger `xk9bq6`, `ftq4h5`),
//! as the resolver finds them, and the decision that settles one. A course's
//! changes are read over every date they join, so the list and a decision
//! read the same conflict.
use super::write::{person_layer, SessionWrite};
use super::CourseSessions;
use crate::error::RuleError;
use crate::rooms::Rooms;
use crate::schedule::course_scope::placement_terms;
use crate::schedule::occurrence::contracts::{
    FieldReview, ReviewLesson, SessionDecision, SessionField, SessionIssue, SessionReview,
};
use crate::schedule::school_reads::SchoolReads;
use crate::schedule::session_diff::{
    Base, Conflict, Decision, Field, Issue, Lesson, Slot, Target, Time, UserEdits,
};
use crate::workspace::dates::parse_civil_date;
use crate::workspace::periods::TeachingPeriod;
use chrono::NaiveDate;
use serde_json::Value;
use std::collections::BTreeSet;

/// Every change of the person's that waits for them, by date.
pub fn session_reviews(
    workspace: &Value,
    school: &SchoolReads,
) -> Result<Vec<SessionReview>, RuleError> {
    let mut reviews = Vec::new();
    for term in placement_terms(workspace) {
        let sessions = CourseSessions::for_term(workspace, school, &term)?;
        for course in sessions.layers.keys() {
            let Some(waiting) = sessions.waiting(course)? else {
                continue;
            };
            for conflict in &waiting.conflicts {
                reviews.extend(sessions.review(course, &waiting, conflict)?);
            }
        }
    }
    let at =
        |review: &SessionReview| (review.changed.date.clone(), review.changed.start_time.clone());
    reviews.sort_by_key(at);
    Ok(reviews)
}

/// What deciding the review `id`, read as `version`, stores. Refused when
/// the review is gone or changed since it was read.
pub fn review_write(
    workspace: &Value,
    school: &SchoolReads,
    id: &str,
    version: &str,
    decision: SessionDecision,
) -> Result<SessionWrite, RuleError> {
    let (course, target) = parse_id(id)?;
    let stale = || RuleError::conflict("This change was settled or changed; read it again.");
    for term in placement_terms(workspace) {
        let sessions = CourseSessions::for_term(workspace, school, &term)?;
        if !sessions.holds(&course, target.slot.date) {
            continue;
        }
        let Some(waiting) = sessions.waiting(&course)? else {
            continue;
        };
        let base = &waiting.base;
        let observed = waiting
            .conflicts
            .iter()
            .find(|conflict| conflict.reference.target() == target)
            .ok_or_else(stale)?;
        let seen = sessions
            .review(&course, &waiting, observed)?
            .ok_or_else(stale)?;
        if seen.version != version {
            return Err(stale());
        }
        let decision = match decision {
            SessionDecision::Follow { field } => Decision::Follow(field.into()),
            SessionDecision::Keep { field } => Decision::Keep(field.into()),
            SessionDecision::Attach { date, start_time, end_time } => {
                let chosen = observed
                    .candidates
                    .iter()
                    .find(|lesson| {
                        shown(lesson, base.clock(), sessions.rooms).is_some_and(|shown| {
                            (
                                shown.date.as_str(),
                                shown.start_time.as_str(),
                                shown.end_time.as_str(),
                            ) == (date.as_str(), start_time.as_str(), end_time.as_str())
                        })
                    })
                    .ok_or_else(stale)?;
                Decision::Attach(chosen.when)
            }
            SessionDecision::Personal if !seen.can_keep_as_own => {
                return Err(RuleError::InvalidInput(
                    "This change cannot become a class of your own.".into(),
                ));
            }
            SessionDecision::Personal => Decision::Personal(observed.as_own()),
            SessionDecision::Discard => Decision::Discard,
        };
        let user = person_layer(workspace, &course);
        let after = base.decide(&user, observed, decision)?;
        return Ok(SessionWrite { course, before: user, after });
    }
    Err(stale())
}

/// Whether a conflict is one of the reviews: a source that disagrees with
/// itself (`Unsettled`) is no change of the person's.
pub(super) fn listed(conflict: &Conflict) -> bool {
    !matches!(conflict.issue, Issue::Unsettled(_))
}

/// The id a change to `target` of `course` is reviewed under.
pub(super) fn id_of(course: &str, target: Target) -> String {
    serde_json::json!({"course": course, "target": target}).to_string()
}

/// A course's changes that wait, and the lessons and layer they were read
/// from.
struct Waiting {
    base: Base,
    user: UserEdits,
    conflicts: Vec<Conflict>,
}

impl CourseSessions<'_> {
    fn title(&self, course: &str) -> String {
        self.courses
            .iter()
            .find(|row| row.meta.id == course)
            .map(|row| row.title.clone())
            .unwrap_or_default()
    }

    /// Whether this term draws `course` on `date`: the one place its
    /// changes there are read.
    fn holds(&self, course: &str, date: NaiveDate) -> bool {
        self.courses.iter().any(|row| row.meta.id == course)
            && self
                .range
                .as_ref()
                .is_some_and(|range| range.contains(&date.to_string()))
    }

    /// The course's published lessons over every date its changes in this
    /// term join, and what of those changes waits for the person. None when
    /// it has no change this term draws.
    fn waiting(&self, course: &str) -> Result<Option<Waiting>, RuleError> {
        let Some(user) = self.layers.get(course) else {
            return Ok(None);
        };
        let days: BTreeSet<NaiveDate> = user
            .changes
            .keys()
            .map(|target| target.slot.date)
            .filter(|date| self.holds(course, *date))
            .collect();
        if days.is_empty() {
            return Ok(None);
        }
        let dates = self.term_reach(course, None);
        let lessons = self.course_lessons(course, &dates, None)?;
        let conflicts = lessons
            .conflicts
            .into_iter()
            .filter(|conflict| days.contains(&conflict.reference.original.date))
            .filter(listed)
            .map(|mut conflict| {
                lessons.base.offer(&lessons.user, &mut conflict);
                conflict
            })
            .collect();
        Ok(Some(Waiting {
            base: lessons.base,
            user: lessons.user,
            conflicts,
        }))
    }

    /// The review a conflict makes, as the shells show it.
    fn review(
        &self,
        course: &str,
        Waiting { base, user, .. }: &Waiting,
        conflict: &Conflict,
    ) -> Result<Option<SessionReview>, RuleError> {
        let clock = base.clock();
        let (issue, fields) = match &conflict.issue {
            Issue::Fields(fields) => (SessionIssue::Fields, fields.clone()),
            Issue::Missing => (SessionIssue::Missing, BTreeSet::new()),
            Issue::Ambiguous => (SessionIssue::Ambiguous, BTreeSet::new()),
            Issue::Occupied => (SessionIssue::Occupied, BTreeSet::new()),
            Issue::Unsettled(_) => return Ok(None),
        };
        let Some(changed) = shown(&conflict.shown, clock, self.rooms) else {
            return Ok(None);
        };
        let neighbour = |slot: Option<Slot>| {
            slot.and_then(|slot| base.get(slot))
                .and_then(|lesson| shown(lesson, clock, self.rooms))
        };
        let mut candidates: Vec<ReviewLesson> = conflict
            .candidates
            .iter()
            .filter_map(|lesson| shown(lesson, clock, self.rooms))
            .collect();
        let suggested = conflict
            .suggested
            .and_then(|slot| {
                conflict
                    .candidates
                    .iter()
                    .find(|lesson| lesson.when == slot)
            })
            .and_then(|lesson| shown(lesson, clock, self.rooms));
        candidates.sort_by_key(|lesson| Some(lesson) != suggested.as_ref());
        let mut review = SessionReview {
            id: id_of(course, conflict.reference.target()),
            version: String::new(),
            course_id: course.to_owned(),
            title: self.title(course),
            issue,
            fields: fields
                .into_iter()
                .map(|field| field_review(field, conflict, clock, self.rooms))
                .collect(),
            changed,
            current: conflict
                .current
                .as_ref()
                .and_then(|lesson| shown(lesson, clock, self.rooms)),
            before: neighbour(conflict.before),
            after: neighbour(conflict.after),
            candidates,
            suggested,
            can_keep_as_own: conflict.can_be_own()
                && base
                    .decide(user, conflict, Decision::Personal(conflict.as_own()))
                    .is_ok(),
        };
        review.version = version_of(&review)?;
        Ok(Some(review))
    }
}

/// The version of a review: a digest of everything it shows, so a decision
/// made on what the person saw is refused once any of it changed.
fn version_of(review: &SessionReview) -> Result<String, RuleError> {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    serde_json::to_string(review)?.hash(&mut hasher);
    Ok(format!("{:016x}", hasher.finish()))
}

fn parse_id(id: &str) -> Result<(String, Target), RuleError> {
    let bad = || RuleError::InvalidInput("Not a review of this app's.".into());
    let value: Value = serde_json::from_str(id).map_err(|_| bad())?;
    let course = value["course"].as_str().ok_or_else(bad)?.to_owned();
    let target = serde_json::from_value(value["target"].clone()).map_err(|_| bad())?;
    Ok((course, target))
}

impl From<SessionField> for Field {
    fn from(field: SessionField) -> Self {
        match field {
            SessionField::When => Field::When,
            SessionField::Room => Field::Room,
            SessionField::Mark => Field::Mark,
            SessionField::Title => Field::Title,
            SessionField::Exam => Field::Exam,
        }
    }
}

impl From<Field> for SessionField {
    fn from(field: Field) -> Self {
        match field {
            Field::When => SessionField::When,
            Field::Room => SessionField::Room,
            Field::Mark => SessionField::Mark,
            Field::Title => SessionField::Title,
            Field::Exam => SessionField::Exam,
        }
    }
}

/// One waiting field: as written when the person changed it, as they set
/// it, and as the lesson has it now.
fn field_review(
    field: Field,
    conflict: &Conflict,
    clock: &[TeachingPeriod],
    rooms: &Rooms,
) -> FieldReview {
    let d = &conflict.prior;
    let now = conflict.current.as_ref();
    let (base, mine, current) = match field {
        Field::When => {
            let text = |slot: &Slot| when(*slot, clock);
            let pair = d.when.as_ref();
            (
                pair.and_then(|d| text(&d.base)),
                pair.and_then(|d| text(&d.mine)),
                now.and_then(|lesson| text(&lesson.when)),
            )
        }
        Field::Room => {
            let pair = d.room.as_ref();
            let label = |room: &Option<String>| room.as_deref().map(|room| rooms.label(room));
            (
                pair.and_then(|d| label(&d.base)),
                pair.and_then(|d| label(&d.mine)),
                now.and_then(|lesson| label(&lesson.room)),
            )
        }
        Field::Mark => {
            let text = |mark| serde_json::to_value(mark).ok()?.as_str().map(str::to_owned);
            let pair = d.mark.as_ref();
            (
                pair.and_then(|d| text(d.base)),
                pair.and_then(|d| text(d.mine)),
                now.and_then(|lesson| text(lesson.mark)),
            )
        }
        Field::Title => {
            let pair = d.title.as_ref();
            (
                pair.and_then(|d| d.base.clone()),
                pair.and_then(|d| d.mine.clone()),
                now.and_then(|lesson| lesson.title.clone()),
            )
        }
        Field::Exam => {
            let text = |exam: &Option<crate::schedule::session_diff::Exam>| {
                let exam = exam.as_ref()?;
                let date = exam.date.map(|date| date.to_string());
                let time = exam.time.and_then(|time| clock_text(time, clock));
                let parts: Vec<String> = [
                    date,
                    time,
                    exam.room.as_deref().map(|room| rooms.label(room)),
                ]
                .into_iter()
                .flatten()
                .collect();
                (!parts.is_empty()).then(|| parts.join(" "))
            };
            let pair = d.exam.as_ref();
            (
                pair.and_then(|d| text(&d.base)),
                pair.and_then(|d| text(&d.mine)),
                now.and_then(|lesson| text(&lesson.exam)),
            )
        }
    };
    FieldReview {
        field: field.into(),
        base,
        mine,
        current,
    }
}

/// A lesson as a review shows it: its date and times through the person's
/// teaching clock.
fn shown(lesson: &Lesson, clock: &[TeachingPeriod], rooms: &Rooms) -> Option<ReviewLesson> {
    let (date, start, end) = lesson.when.span(clock).ok()?;
    Some(ReviewLesson {
        date: date.to_string(),
        start_time: start.format("%H:%M").to_string(),
        end_time: end.format("%H:%M").to_string(),
        room: lesson.room.as_deref().map(|room| rooms.label(room)),
        mark: lesson.mark,
    })
}

fn when(slot: Slot, clock: &[TeachingPeriod]) -> Option<String> {
    let (date, start, end) = slot.span(clock).ok()?;
    Some(format!("{date} {}–{}", start.format("%H:%M"), end.format("%H:%M")))
}

fn clock_text(time: Time, clock: &[TeachingPeriod]) -> Option<String> {
    let probe = Slot {
        date: parse_civil_date("2000-01-01").ok()?,
        time,
    };
    let (_, start, end) = probe.span(clock).ok()?;
    Some(format!("{}–{}", start.format("%H:%M"), end.format("%H:%M")))
}
