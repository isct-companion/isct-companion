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
    pub(super) lessons: BTreeMap<Slot, Lesson>,
    pub(super) ambiguous: BTreeSet<Slot>,
    pub(super) clock: Vec<TeachingPeriod>,
    pub(super) timeline: BTreeMap<(Span, Slot), Slot>,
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
        rows: impl IntoIterator<Item = Feed>,
    ) -> Checked<Self> {
        validate_teaching_periods(clock)?;
        if course.trim().is_empty() {
            return Err(RuleError::InvalidInput("Missing offering".into()));
        }
        let mut result = Self {
            course: course.into(),
            availability,
            lessons: BTreeMap::new(),
            ambiguous: BTreeSet::new(),
            clock: clock.to_vec(),
            timeline: BTreeMap::new(),
        };
        let mut groups = BTreeMap::<Slot, Sources>::new();
        for Feed {
            source,
            slot,
            facts,
        } in rows
        {
            slot.validate()?;
            let group = groups.entry(slot).or_default();
            if group.get(&source).is_some_and(|old| old != &facts) {
                // Two distinguishable rows at the same source address cannot
                // be merged by array order. Keep the address unavailable.
                result.ambiguous.insert(slot);
            }
            group.insert(source, facts);
        }
        for (slot, sources) in groups {
            if result.ambiguous.contains(&slot) {
                continue;
            }
            if !TIMETABLE
                .iter()
                .find_map(|s| sources.get(s))
                .is_some_and(Option::is_some)
            {
                continue;
            }
            let lesson = Lesson {
                when: slot,
                room: first(&sources, &TIMETABLE, |s| &s.room).flatten(),
                mark: first(&sources, &TIMETABLE, |s| &s.mark).unwrap_or(SessionMark::Class),
                title: first(&sources, &CATALOG, |s| &s.title).flatten(),
                exam: first(&sources, &TIMETABLE, |s| &s.exam).flatten(),
            };
            lesson.validate()?;
            result.timeline.insert((slot.span(clock)?, slot), slot);
            result.lessons.insert(slot, lesson);
        }
        Ok(result)
    }

    pub fn get(&self, slot: Slot) -> Option<&Lesson> {
        self.lessons.get(&slot)
    }

    pub(super) fn check(&self, user: &UserEdits) -> Checked<()> {
        if self.course != user.course {
            return Err(RuleError::conflict("Different offering"));
        }
        Ok(())
    }

    pub(super) fn neighbours(&self, slot: Slot) -> Checked<Neighbours> {
        use std::ops::Bound::{Excluded, Unbounded};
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
