//! Rebuild the ordered view from a complete snapshot. Suggestions are
//! deliberately separate from bindings. A high score cannot prove intent.
use super::*;
use crate::text::merge::{three_way, Changed};

#[derive(Debug)]
pub struct Session<'a> {
    pub reference: EditRef,
    pub source: Option<&'a Lesson>,
    pub shown: Lesson,
}

#[derive(Debug, Default)]
pub struct Agenda<'a> {
    pub waiting: bool,
    pub sessions: Vec<Session<'a>>,
    pub conflicts: Vec<Conflict>,
    /// External and user changes currently agree. Do not write a clear
    /// or change the original binding based on this observation alone.
    pub aligned: Vec<EditRef>,
    pub ambiguous: Vec<Slot>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Issue {
    Fields(BTreeSet<Field>),
    Missing,
    Ambiguous,
    Occupied,
}

/// The reader can show the prior base and the person's value even if the
/// published lesson has gone. Neighbours are context, never part of its key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conflict {
    pub reference: EditRef,
    pub issue: Issue,
    pub current: Option<Lesson>,
    pub before: Option<Slot>,
    pub after: Option<Slot>,
    pub candidates: Vec<Lesson>,
    pub suggested: Option<Slot>,
    pub prior: Delta,
}

/// Moves that must wait for the person, and the lessons that do not take
/// place and so give their time to a move shown on top of them.
struct Collisions {
    blocked: BTreeSet<Slot>,
    displaced: BTreeMap<Slot, Vec<Slot>>,
}

fn conflict<T: Eq>(d: &Option<Difference<T>>, new: &T) -> bool {
    d.as_ref()
        .is_some_and(|v| three_way(&v.base, &v.mine, new) == Changed::Conflict)
}

fn fields(d: &Delta, new: &Lesson) -> BTreeSet<Field> {
    [
        (Field::When, conflict(&d.when, &new.when)),
        (Field::Room, conflict(&d.room, &new.room)),
        (Field::Mark, conflict(&d.mark, &new.mark)),
        (Field::Exam, conflict(&d.exam, &new.exam)),
        (Field::Title, conflict(&d.title, &new.title)),
    ]
    .into_iter()
    .filter_map(|(field, changed)| changed.then_some(field))
    .collect()
}

impl Base {
    fn reference(&self, original: Slot) -> EditRef {
        EditRef {
            course: self.course.clone(),
            original,
        }
    }

    fn review(&self, original: Slot, d: &Delta, issue: Issue) -> Checked<Conflict> {
        let target = self.canonical(d.bound(original));
        let span = target.span(&self.clock)?;
        let mut context = self.neighbours(target)?;
        let mut candidates = vec![];
        let mut ranked = vec![];
        let mut include = |s: Slot, other: Span| {
            if let Some(lesson) = self.get(s) {
                candidates.push(lesson.clone());
                let distance = (span.0.and_time(span.1) - other.0.and_time(other.1))
                    .num_minutes()
                    .abs();
                ranked.push((!overlaps(span, other), distance, s));
            }
        };
        if matches!(issue, Issue::Missing | Issue::Occupied) {
            // Do not widen a window using the current array positions. Use
            // surviving fences from when the person actually saw the lesson.
            let old = d.nearby.unwrap_or_default();
            let left = old.before.and_then(|s| self.identity(s));
            let right = old.after.and_then(|s| self.identity(s));
            let low = left.map(|s| s.span(&self.clock)).transpose()?;
            let high = right.map(|s| s.span(&self.clock)).transpose()?;
            let dest = d
                .when
                .as_ref()
                .map(|w| w.mine.span(&self.clock))
                .transpose()?;
            for ((other, _), &s) in &self.timeline {
                let inside = low.is_none_or(|l| l < *other) && high.is_none_or(|r| *other < r);
                let bounded = low.is_some() && high.is_some();
                if overlaps(span, *other)
                    || dest.is_some_and(|to| overlaps(to, *other))
                    || (inside && (bounded || other.0 == span.0))
                {
                    include(s, *other);
                }
            }
            if let Some(first) = candidates.first() {
                context.before = left.or(self.neighbours(first.when)?.before);
                if let Some(last) = candidates.last() {
                    context.after = right.or(self.neighbours(last.when)?.after);
                }
            }
        }
        ranked.sort();
        let suggested = match ranked.as_slice() {
            [a, b, ..] if (a.0, a.1) == (b.0, b.1) => None,
            [a, ..] => Some(a.2),
            [] => None,
        };
        Ok(Conflict {
            reference: self.reference(original),
            issue,
            current: self.get(target).cloned(),
            before: context.before,
            after: context.after,
            candidates,
            suggested,
            prior: d.clone(),
        })
    }

    fn agrees_with_move(&self, d: &Delta, target: Slot) -> Checked<bool> {
        let Some(moved) = &d.when else {
            return Ok(false);
        };
        if d.presence.is_some()
            || d.room.is_some()
            || d.title.is_some()
            || d.exam.is_some()
            || d.mark.is_some()
            || self.identity(moved.mine).is_none()
        {
            return Ok(false);
        }
        let mine = self.canonical(moved.mine);
        let from = target.span(&self.clock)?;
        let to = moved.mine.span(&self.clock)?;
        Ok(!self
            .timeline
            .iter()
            .any(|((other, _), s)| *s != mine && (overlaps(*other, from) || overlaps(*other, to))))
    }

    /// Where this person sees a published lesson, and whether it takes place.
    /// A hidden lesson is not shown at all.
    fn standing(&self, slot: Slot, user: &UserEdits) -> Option<(Lesson, bool)> {
        let lesson = self.get(slot)?.clone();
        let edit = user
            .changes
            .iter()
            .find(|(&k, d)| self.canonical(d.bound(k)) == slot)
            .map(|(_, d)| d);
        let shown = match edit {
            Some(d) if d.hidden() => return None,
            Some(d) => d.apply(lesson).display(),
            None => lesson.display(),
        };
        let held = shown.mark != SessionMark::Cancelled;
        Some((shown, held))
    }

    /// Neither a second personal addition nor a competing move can win by
    /// traversal order. Keep both patches for a decision on the collision.
    /// A lesson that does not take place yields its time to the one moved
    /// onto it (kgtded); the second map lists what each move displaces.
    fn collisions(&self, user: &UserEdits) -> Checked<Collisions> {
        let mut dests = Vec::new();
        let mut blocked = BTreeSet::new();
        let mut displaced = BTreeMap::<Slot, Vec<Slot>>::new();
        for (&key, d) in &user.changes {
            let target = self.canonical(d.bound(key));
            if d.hidden() || (!d.added() && self.get(target).is_none()) {
                continue;
            }
            let basis = self
                .get(target)
                .cloned()
                .unwrap_or_else(|| Lesson::empty(target));
            let shown = d.apply(basis.clone()).display();
            if !d.added() && shown.when == basis.display().when {
                continue;
            }
            let dest = shown.when.span(&self.clock)?;
            for &s in self.timeline.values().filter(|&&s| s != target) {
                let Some((occupant, held)) = self.standing(s, user) else {
                    continue;
                };
                if !overlaps(dest, occupant.when.span(&self.clock)?) {
                    continue;
                }
                if held {
                    blocked.insert(key);
                } else {
                    displaced.entry(key).or_default().push(s);
                }
            }
            for &(previous, span) in &dests {
                if overlaps(dest, span) {
                    blocked.extend([previous, key]);
                }
            }
            dests.push((key, dest));
        }
        Ok(Collisions { blocked, displaced })
    }

    /// For a missing or newly occupied address, only the person may
    /// transfer fields. Equal results need no new binding or cloud write.
    fn baseline(&self, key: Slot, d: &Delta, agenda: &mut Agenda<'_>) -> Checked<Option<Lesson>> {
        let target = self.canonical(d.bound(key));
        match self.get(target) {
            Some(current) if d.added() => {
                if *current == d.apply(Lesson::empty(target)) {
                    agenda.aligned.push(self.reference(key));
                } else {
                    agenda.conflicts.push(self.review(key, d, Issue::Occupied)?);
                }
            }
            Some(current) => return Ok(Some(current.clone())),
            None if d.added() => return Ok(Some(Lesson::empty(target))),
            None if self.agrees_with_move(d, target)? => agenda.aligned.push(self.reference(key)),
            None => {
                let review = self.review(key, d, Issue::Missing)?;
                if !d.hidden() || !review.candidates.is_empty() {
                    agenda.conflicts.push(review);
                }
            }
        }
        Ok(None)
    }

    pub fn resolve<'a>(&'a self, user: &UserEdits) -> Checked<Agenda<'a>> {
        self.check(user)?;
        if self.availability == Availability::Waiting {
            return Ok(Agenda {
                waiting: true,
                ..Agenda::default()
            });
        }
        let mut agenda = Agenda {
            ambiguous: self.ambiguous.iter().copied().collect(),
            ..Agenda::default()
        };
        let mut visible: BTreeMap<_, _> = self
            .lessons
            .iter()
            .map(|(&s, l)| {
                (
                    s,
                    Session {
                        reference: self.reference(s),
                        source: Some(l),
                        shown: l.clone().display(),
                    },
                )
            })
            .collect();
        let mut claims = BTreeMap::<Slot, usize>::new();
        for (&key, d) in &user.changes {
            *claims.entry(self.canonical(d.bound(key))).or_default() += 1;
        }
        let Collisions { blocked, displaced } = self.collisions(user)?;
        let mut yielded = BTreeSet::new();
        for (&key, d) in &user.changes {
            let target = self.canonical(d.bound(key));
            let source = self.get(target);
            if self.is_ambiguous(target)
                || claims.get(&target) != Some(&1)
                || (self.canonical(key) != target && self.get(key).is_some())
            {
                agenda
                    .conflicts
                    .push(self.review(key, d, Issue::Ambiguous)?);
                continue;
            }
            if blocked.contains(&key) {
                agenda.conflicts.push(self.review(key, d, Issue::Occupied)?);
                continue;
            }
            let Some(lesson) = self.baseline(key, d, &mut agenda)? else {
                continue;
            };
            if d.hidden() {
                visible.remove(&target);
                continue;
            }
            let shown = d.apply(lesson.clone()).display();
            let changed = fields(d, &lesson);
            if !changed.is_empty() {
                agenda
                    .conflicts
                    .push(self.review(key, d, Issue::Fields(changed))?);
            }
            visible.insert(
                target,
                Session {
                    reference: self.reference(key),
                    source,
                    shown,
                },
            );
            yielded.extend(displaced.get(&key).into_iter().flatten().copied());
        }
        for slot in yielded {
            visible.remove(&slot);
        }
        let mut sorted = visible
            .into_values()
            .map(|row| Ok((row.shown.when.span(&self.clock)?, row)))
            .collect::<Checked<Vec<_>>>()?;
        sorted.sort_by_key(|(span, _)| *span);
        agenda.sessions = sorted.into_iter().map(|(_, session)| session).collect();
        Ok(agenda)
    }
}
