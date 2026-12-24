//! Input is already expanded onto actual dates by the timetable, school
//! calendar and exam adapters. A refresh replaces that source's snapshot.
use super::*;
use crate::workspace::periods::validate_teaching_periods;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Source {
    Derived,
    Subscription,
    School,
}
use Source::{Derived, School, Subscription};

// The order is high to low. These closed lists also specify which sources
// can contribute. Neither a cloud copy nor a user edit is an external source.
const TIMETABLE: [Source; 3] = [School, Subscription, Derived];
const CATALOG: [Source; 3] = [Subscription, School, Derived];

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Published {
    pub room: Input<Option<String>>,
    pub mark: Input<SessionMark>,
    pub title: Input<Option<String>>,
    pub exam: Input<Option<Exam>>,
}

#[derive(Clone, Debug)]
pub struct Feed {
    pub source: Source,
    pub slot: Slot,
    /// An explicit withdrawal. A cancellation is a present, cancelled lesson.
    pub facts: Option<Published>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Availability {
    Waiting,
    Complete,
}

#[derive(Clone, Debug)]
pub struct Base {
    pub(super) course: String,
    pub(super) availability: Availability,
    /// Keyed by each lesson's identity: the slot of its lowest-priority
    /// source, which stays put when a higher source adds or moves a row.
    pub(super) lessons: BTreeMap<Slot, Lesson>,
    /// Every published slot of a lesson, mapped to that lesson's identity.
    pub(super) aliases: BTreeMap<Slot, Slot>,
    pub(super) ambiguous: BTreeSet<Slot>,
    ambiguous_spans: Vec<Span>,
    pub(super) clock: Vec<TeachingPeriod>,
    pub(super) timeline: BTreeMap<(Span, Slot), Slot>,
}

struct Row {
    span: Span,
    source: Source,
    slot: Slot,
    facts: Option<Published>,
}

type Sources = BTreeMap<Source, Option<Published>>;

fn first<T: Clone>(
    sources: &Sources,
    order: &[Source],
    field: impl Fn(&Published) -> &Input<T>,
) -> Option<T> {
    order
        .iter()
        .find_map(|source| match field(sources.get(source)?.as_ref()?) {
            Input::Missing => None,
            Input::Value(v) => Some(v.clone()),
        })
}

impl Base {
    pub fn fold(
        course: &str,
        clock: &[TeachingPeriod],
        availability: Availability,
        rows_in: impl IntoIterator<Item = Feed>,
    ) -> Checked<Self> {
        validate_teaching_periods(clock)?;
        if course.trim().is_empty() {
            return Err(RuleError::InvalidInput("Missing offering".into()));
        }
        let mut result = Self {
            course: course.into(),
            availability,
            lessons: BTreeMap::new(),
            aliases: BTreeMap::new(),
            ambiguous: BTreeSet::new(),
            ambiguous_spans: Vec::new(),
            clock: clock.to_vec(),
            timeline: BTreeMap::new(),
        };
        let mut rows = Vec::new();
        for Feed {
            source,
            slot,
            facts,
        } in rows_in
        {
            slot.validate()?;
            rows.push(Row {
                span: slot.span(clock)?,
                source,
                slot,
                facts,
            });
        }
        // Records whose times overlap are one slot (kgtded): periods and
        // clock times are compared in minutes, and overlap groups
        // transitively, so sorting by start and sweeping is enough.
        rows.sort_by_key(|row| (row.span, row.slot, row.source));
        let mut groups: Vec<(Span, Vec<Row>)> = Vec::new();
        for row in rows {
            match groups.last_mut() {
                Some((span, group)) if overlaps(*span, row.span) => {
                    span.2 = span.2.max(row.span.2);
                    group.push(row);
                }
                _ => groups.push((row.span, vec![row])),
            }
        }
        for (span, group) in groups {
            result.add(span, group)?;
        }
        Ok(result)
    }

    fn add(&mut self, span: Span, group: Vec<Row>) -> Checked<()> {
        let mut sources = BTreeMap::<Source, (Slot, Option<Published>)>::new();
        let mut ambiguous = false;
        for row in &group {
            match sources.get(&row.source) {
                // Two distinguishable rows of one source in one slot cannot
                // be merged by array order. Keep the slot unavailable.
                Some((slot, facts)) => ambiguous |= (slot, facts) != (&row.slot, &row.facts),
                None => {
                    sources.insert(row.source, (row.slot, row.facts.clone()));
                }
            }
        }
        if ambiguous {
            self.ambiguous.extend(group.iter().map(|row| row.slot));
            self.ambiguous_spans.push(span);
            return Ok(());
        }
        if !TIMETABLE
            .iter()
            .find_map(|s| sources.get(s))
            .is_some_and(|(_, facts)| facts.is_some())
        {
            return Ok(());
        }
        let Some(identity) = TIMETABLE
            .iter()
            .rev()
            .find_map(|s| sources.get(s).filter(|(_, facts)| facts.is_some()))
            .map(|(slot, _)| *slot)
        else {
            return Ok(());
        };
        let facts: Sources = sources
            .into_iter()
            .map(|(source, (_, facts))| (source, facts))
            .collect();
        let lesson = Lesson {
            when: identity,
            room: first(&facts, &TIMETABLE, |s| &s.room).flatten(),
            mark: first(&facts, &TIMETABLE, |s| &s.mark).unwrap_or(SessionMark::Class),
            title: first(&facts, &CATALOG, |s| &s.title).flatten(),
            exam: first(&facts, &TIMETABLE, |s| &s.exam).flatten(),
        };
        lesson.validate()?;
        for row in &group {
            self.aliases.insert(row.slot, identity);
        }
        self.timeline
            .insert((identity.span(&self.clock)?, identity), identity);
        self.lessons.insert(identity, lesson);
        Ok(())
    }

    /// The lesson a slot names: one of its published slots, or else the one
    /// lesson whose time overlaps it. None when it names none or several.
    pub(super) fn identity(&self, slot: Slot) -> Option<Slot> {
        if let Some(&id) = self.aliases.get(&slot) {
            return Some(id);
        }
        let span = slot.span(&self.clock).ok()?;
        let mut hits = self
            .timeline
            .iter()
            .filter(|((other, _), _)| overlaps(span, *other))
            .map(|(_, &id)| id);
        let one = hits.next()?;
        hits.next().is_none().then_some(one)
    }

    /// The lesson a slot names, or the slot itself when it names none.
    pub fn canonical(&self, slot: Slot) -> Slot {
        self.identity(slot).unwrap_or(slot)
    }

    pub(super) fn is_ambiguous(&self, slot: Slot) -> bool {
        self.ambiguous.contains(&slot)
            || slot
                .span(&self.clock)
                .is_ok_and(|span| self.ambiguous_spans.iter().any(|a| overlaps(*a, span)))
    }

    pub fn course(&self) -> &str {
        &self.course
    }

    pub fn get(&self, slot: Slot) -> Option<&Lesson> {
        self.lessons.get(&self.identity(slot)?)
    }

    pub(super) fn check(&self, user: &UserEdits) -> Checked<()> {
        if self.course != user.course {
            return Err(RuleError::conflict("Different offering"));
        }
        Ok(())
    }

    pub(super) fn neighbours(&self, slot: Slot) -> Checked<Neighbours> {
        use std::ops::Bound::{Excluded, Unbounded};
        let slot = self.canonical(slot);
        let key = (slot.span(&self.clock)?, slot);
        Ok(Neighbours {
            before: self
                .timeline
                .range(..key)
                .next_back()
                .map(|(_, slot)| *slot),
            after: self
                .timeline
                .range((Excluded(key), Unbounded))
                .next()
                .map(|(_, slot)| *slot),
        })
    }
}
