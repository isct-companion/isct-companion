//! Input is already expanded onto actual dates by the timetable, school
//! calendar and exam adapters. A refresh replaces that source's snapshot.
use super::*;
use crate::rooms::Rooms;
use crate::workspace::periods::validate_teaching_periods;

use crate::layered::Sources as Rows;
use Source::{Derived, School, Subscription};

// Presence follows the timetable order, high to low; each field's own order
// is in `layered_fields!`. Neither a cloud copy nor a user edit is a source.
const TIMETABLE: [Source; 3] = [School, Subscription, Derived];

/// A room's text, empty for none.
pub(super) fn named(room: &Option<String>) -> &str {
    room.as_deref().unwrap_or_default()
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
    pub(crate) course: String,
    pub(crate) availability: Availability,
    /// Keyed by each lesson's identity: the slot of its lowest-priority
    /// source, which stays put when a higher source adds or moves a row.
    pub(super) lessons: BTreeMap<Slot, Lesson>,
    /// Every published slot of a lesson, mapped to that lesson's identity.
    pub(super) aliases: BTreeMap<Slot, Slot>,
    /// Fields one source states differently in rows of one lesson, by the
    /// lesson's identity: shown as its first row states them, and left for
    /// the person to settle.
    pub(super) unsettled: BTreeMap<Slot, BTreeSet<Field>>,
    pub(super) clock: Vec<TeachingPeriod>,
    /// What tells two spellings of one room from two rooms.
    pub(super) rooms: Rooms,
    pub(super) timeline: BTreeMap<(Span, Slot), Slot>,
}

struct Row {
    span: Span,
    source: Source,
    slot: Slot,
    facts: Option<Published>,
}

impl Base {
    pub fn fold(
        course: &str,
        clock: &[TeachingPeriod],
        rooms: &Rooms,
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
            unsettled: BTreeMap::new(),
            clock: clock.to_vec(),
            rooms: rooms.clone(),
            timeline: BTreeMap::new(),
        };
        let mut rows = Vec::new();
        for Feed { source, slot, facts } in rows_in {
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
        for (_, group) in groups {
            result.add(group)?;
        }
        Ok(result)
    }

    fn add(&mut self, group: Vec<Row>) -> Checked<()> {
        let mut by_source = BTreeMap::<Source, Vec<&Row>>::new();
        for row in &group {
            by_source.entry(row.source).or_default().push(row);
        }
        // One source's rows over one time are one lesson (kgtded): its time
        // spans them all, and the facts they share stand. Where they state a
        // field differently, the first row's value shows and the field waits
        // for the person; the lesson is never hidden for it.
        let mut unsettled = BTreeSet::new();
        let mut sources = BTreeMap::<Source, (Slot, Option<Published>)>::new();
        for (source, rows) in by_source {
            let slot = spanning(&rows, &self.clock)?;
            let mut present = rows.iter().filter_map(|row| row.facts.as_ref());
            let facts = present.next().cloned();
            if let Some(first) = &facts {
                for other in present {
                    let mut differing = first.differing(other);
                    if let (Input::Value(a), Input::Value(b)) = (&first.room, &other.room) {
                        differing.retain(|field| *field != Field::Room || !self.same_room(a, b));
                    }
                    unsettled.extend(differing);
                }
            }
            sources.insert(source, (slot, facts));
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
        let facts: Rows<Published> = sources
            .into_iter()
            .map(|(source, (_, facts))| (source, facts))
            .collect();
        let lesson = Lesson::published(identity, &facts);
        lesson.validate()?;
        for row in &group {
            self.aliases.insert(row.slot, identity);
        }
        self.timeline
            .insert((identity.span(&self.clock)?, identity), identity);
        self.lessons.insert(identity, lesson);
        if !unsettled.is_empty() {
            self.unsettled.insert(identity, unsettled);
        }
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

    pub fn course(&self) -> &str {
        &self.course
    }

    /// The teaching clock the lessons' periods are read through.
    pub fn clock(&self) -> &[TeachingPeriod] {
        &self.clock
    }

    /// Whether two rooms are one, however each is spelled.
    pub(super) fn same_room(&self, a: &Option<String>, b: &Option<String>) -> bool {
        self.rooms.table().same(named(a), named(b))
    }

    pub fn rooms(&self) -> &Rooms {
        &self.rooms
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

    pub(crate) fn neighbours(&self, slot: Slot) -> Checked<Neighbours> {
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

/// The slot rows of one source over one time make: from the earliest start
/// to the latest end, in periods when every row gives periods.
fn spanning(rows: &[&Row], clock: &[TeachingPeriod]) -> Checked<Slot> {
    let first = rows
        .first()
        .ok_or_else(|| RuleError::InvalidInput("Empty slot".into()))?;
    if rows.len() == 1 {
        return Ok(first.slot);
    }
    let periods: Option<Vec<[u8; 2]>> = rows
        .iter()
        .map(|row| match row.slot.time {
            Time::Periods(pair) => Some(pair),
            Time::Clock { .. } => None,
        })
        .collect();
    let time = match periods {
        Some(pairs) => Time::Periods(
            pairs
                .iter()
                .fold(pairs[0], |[a, b], [c, d]| [a.min(*c), b.max(*d)]),
        ),
        None => Time::Clock {
            start: rows
                .iter()
                .fold(first.span.1, |start, row| start.min(row.span.1)),
            end: rows
                .iter()
                .fold(first.span.2, |end, row| end.max(row.span.2)),
        },
    };
    let slot = Slot { date: first.slot.date, time };
    slot.span(clock)?;
    Ok(slot)
}
