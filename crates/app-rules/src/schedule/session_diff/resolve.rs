//! Rebuild the ordered view from a complete snapshot. Suggestions are
//! deliberately separate from bindings. A high score cannot prove intent.
use super::*;
use crate::layered::conflict;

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
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Issue {
    Fields(BTreeSet<Field>),
    Missing,
    Ambiguous,
    /// One source states these fields differently for the lesson.
    Unsettled(BTreeSet<Field>),
    Occupied,
}

impl Issue {
    /// Only a placement choice for an added lesson stays an addition.
    /// An occupied lesson may instead be attached to a published one.
    pub(super) fn chooses_addition(&self, target: Target) -> bool {
        target.added && *self == Self::Ambiguous
    }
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
    /// The lesson as the person's change shows it (`Base::shown`): where it
    /// would take place, a marked exam's own date, time and room included.
    pub shown: Lesson,
}

/// Moves that must wait for the person, and the lessons that do not take
/// place and so give their time to a move shown on top of them.
struct Collisions {
    blocked: BTreeSet<Target>,
    displaced: BTreeMap<Target, Vec<Slot>>,
}

/// The lessons a waiting change may belong to, those on either side of them,
/// and the one to suggest.
struct Candidates {
    lessons: Vec<Lesson>,
    context: Neighbours,
    suggested: Option<Slot>,
}

fn fields(d: &Delta, new: &Lesson) -> BTreeSet<Field> {
    let when = conflict(&d.when, &new.when).then_some(Field::When);
    when.into_iter().chain(d.field_conflicts(new)).collect()
}

impl Base {
    pub(crate) fn reference(&self, key: Target) -> EditRef {
        EditRef {
            course: self.course.clone(),
            original: key.slot,
            added: key.added,
        }
    }

    /// The lesson the person's change to `key` names: a published one by
    /// the lesson its slot names, one they added by its own slot.
    pub(super) fn target_of(&self, key: Target) -> Slot {
        if key.added {
            key.slot
        } else {
            self.canonical(key.slot)
        }
    }

    /// The lesson `key` names, by the slot the lessons go by (`target_of`).
    pub(crate) fn named(&self, key: Target) -> Target {
        Target {
            slot: self.target_of(key),
            added: key.added,
        }
    }

    /// The lesson as the person's change to `key` shows it: their values
    /// over the published lesson it names (an empty one where it is gone or
    /// is theirs), with a marked exam's own date, time and room. Collisions,
    /// reviews and the agenda all read this one.
    pub(crate) fn shown(&self, key: Target, d: &Delta) -> Lesson {
        d.apply(self.basis(key)).display()
    }

    fn basis(&self, key: Target) -> Lesson {
        let target = self.target_of(key);
        match self.get(target) {
            Some(lesson) if !key.added => lesson.clone(),
            _ => Lesson::empty(target),
        }
    }

    fn review(&self, user: &UserEdits, key: Target, d: &Delta, issue: Issue) -> Checked<Conflict> {
        let target = self.target_of(key);
        let span = target.span(&self.clock)?;
        // Where the change would take the lesson, a marked exam's own date
        // and time included: candidates are ranked by how near they are to
        // it, so the one suggested is one the change can go to.
        let dest = self.shown(key, d).when.span(&self.clock)?;
        let found = if issue.chooses_addition(key) {
            Candidates {
                lessons: self.placed_lessons(user, key, d),
                context: self.neighbours(target)?,
                suggested: None,
            }
        } else if matches!(issue, Issue::Missing | Issue::Occupied | Issue::Ambiguous) {
            self.lessons_nearby(target, span, dest, d.nearby)?
        } else {
            Candidates {
                lessons: Vec::new(),
                context: self.neighbours(target)?,
                suggested: None,
            }
        };
        Ok(Conflict {
            reference: self.reference(key),
            issue,
            current: self.get(target).cloned(),
            before: found.context.before,
            after: found.context.after,
            candidates: found.lessons,
            suggested: found.suggested,
            prior: d.clone(),
            shown: self.shown(key, d),
        })
    }

    /// The times devices placed the person's own lesson `key` at, in order.
    /// These are alternative times of the person's own class. The published
    /// timetable supplies context but cannot name that class.
    fn placed_lessons(&self, user: &UserEdits, key: Target, d: &Delta) -> Vec<Lesson> {
        let mut times = BTreeMap::new();
        let placed = user.placed.get(&key).into_iter().flatten();
        for at in placed.filter(|at| at.added) {
            if let Ok(span) = at.slot.span(&self.clock) {
                let mut lesson = Lesson::empty(at.slot);
                d.apply_fields(&mut lesson);
                times.insert(span, lesson);
            }
        }
        times.into_values().collect()
    }

    /// The published lessons a change to the lesson at `target` (`span`) that
    /// goes to `dest` may belong to now, and the one nearest to `dest`.
    fn lessons_nearby(
        &self,
        target: Slot,
        span: Span,
        dest: Span,
        nearby: Option<Neighbours>,
    ) -> Checked<Candidates> {
        // Do not widen a window using the current array positions. Use
        // the fences from when the person actually saw the lesson: one
        // recorded as none was the term's edge; one that is gone since
        // leaves that side unknown, and the search stays on the day.
        let old = nearby.unwrap_or_default();
        let left = old.before.and_then(|s| self.identity(s));
        let right = old.after.and_then(|s| self.identity(s));
        let low = left.map(|s| s.span(&self.clock)).transpose()?;
        let high = right.map(|s| s.span(&self.clock)).transpose()?;
        let known = |fence: Option<Slot>, found: Option<Slot>| fence.is_none() || found.is_some();
        let bounded = nearby.is_some() && known(old.before, left) && known(old.after, right);

        let mut lessons = Vec::new();
        let mut ranked = Vec::new();
        for (&(other, _), &slot) in &self.timeline {
            let inside = low.is_none_or(|low| low < other) && high.is_none_or(|high| other < high);
            let near = overlaps(span, other)
                || overlaps(dest, other)
                || (inside && (bounded || other.0 == span.0));
            // Looked up only when near: a lesson folded from two meetings can
            // take a search of the whole term.
            let Some(lesson) = near.then(|| self.get(slot)).flatten() else {
                continue;
            };
            lessons.push(lesson.clone());
            let apart = dest.0.and_time(dest.1) - other.0.and_time(other.1);
            ranked.push((!overlaps(dest, other), apart.num_minutes().abs(), slot));
        }
        ranked.sort();
        let suggested = match ranked.as_slice() {
            [a, b, ..] if (a.0, a.1) == (b.0, b.1) => None,
            [a, ..] => Some(a.2),
            [] => None,
        };

        let mut context = self.neighbours(target)?;
        if let (Some(first), Some(last)) = (lessons.first(), lessons.last()) {
            context.before = left.or(self.neighbours(first.when)?.before);
            context.after = right.or(self.neighbours(last.when)?.after);
        }
        Ok(Candidates { lessons, context, suggested })
    }

    fn agrees_with_move(&self, d: &Delta, target: Slot) -> Checked<bool> {
        let Some(moved) = &d.when else {
            return Ok(false);
        };
        if d.presence.is_some() || d.fields_changed() || self.identity(moved.mine).is_none() {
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

    /// The person's change to the published lesson `slot`.
    fn change_of<'u>(&self, user: &'u UserEdits, slot: Slot) -> Option<&'u Delta> {
        let mut changes = user.changes.iter();
        let named = changes.find(|(key, _)| !key.added && self.target_of(**key) == slot);
        named.map(|(_, d)| d)
    }

    /// Where this person sees a published lesson, and whether it takes place.
    /// A hidden lesson is not shown at all.
    pub fn standing(&self, slot: Slot, user: &UserEdits) -> Option<(Lesson, bool)> {
        let lesson = self.get(slot)?.clone();
        let shown = match self.change_of(user, slot) {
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
        let mut displaced = BTreeMap::<Target, Vec<Slot>>::new();
        for (&key, d) in &user.changes {
            let target = self.target_of(key);
            if d.hidden() || (!key.added && self.get(target).is_none()) {
                continue;
            }
            let basis = self.basis(key);
            let shown = self.shown(key, d);
            if !key.added && shown.when == basis.display().when {
                continue;
            }
            let dest = shown.when.span(&self.clock)?;
            for &s in self.timeline.values() {
                // A published lesson is the slot's own unless the person's
                // change moved it; one they added meets every lesson there.
                if !key.added && s == target {
                    continue;
                }
                let Some((occupant, held)) = self.standing(s, user) else {
                    continue;
                };
                if !overlaps(dest, occupant.when.span(&self.clock)?) {
                    continue;
                }
                // The school publishing the very lesson the person added is
                // agreement, not a collision (`baseline`).
                if key.added && occupant == d.apply(Lesson::empty(target)).display() {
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
    fn baseline(
        &self,
        key: Target,
        d: &Delta,
        user: &UserEdits,
        conflicts: &mut Vec<Conflict>,
    ) -> Checked<Option<Lesson>> {
        let target = self.target_of(key);
        if key.added {
            // The school now publishes the lesson the person added, and the
            // person left it where it is: the two agree, and the published
            // one shows.
            let own = d.apply(Lesson::empty(target)).display();
            let standing = self
                .timeline
                .values()
                .filter_map(|&s| self.standing(s, user))
                .any(|(shown, _)| shown == own);
            if standing {
                return Ok(None);
            }
            return Ok(Some(Lesson::empty(target)));
        }
        match self.get(target) {
            Some(current) => return Ok(Some(current.clone())),
            // The school moved the lesson where the person did: they agree.
            None if self.agrees_with_move(d, target)? => {}
            None => {
                let review = self.review(user, key, d, Issue::Missing)?;
                if !d.hidden() || !review.candidates.is_empty() {
                    conflicts.push(review);
                }
            }
        }
        Ok(None)
    }

    /// The course as the person sees it, and what of their changes waits for
    /// them.
    pub fn resolve<'a>(&'a self, user: &UserEdits) -> Checked<Agenda<'a>> {
        self.check(user)?;
        if self.availability == Availability::Waiting {
            return Ok(Agenda {
                waiting: true,
                ..Agenda::default()
            });
        }

        let mut conflicts = Vec::new();
        let mut visible = self.published_sessions();
        self.apply_changes(user, &mut visible, &mut conflicts)?;
        self.ask_unsettled(user, &visible, &mut conflicts)?;

        let mut sorted = visible
            .into_values()
            .map(|row| Ok((row.shown.when.span(&self.clock)?, row)))
            .collect::<Checked<Vec<_>>>()?;
        sorted.sort_by_key(|(span, _)| *span);
        Ok(Agenda {
            waiting: false,
            sessions: sorted.into_iter().map(|(_, session)| session).collect(),
            conflicts,
        })
    }

    fn published_sessions(&self) -> BTreeMap<Target, Session<'_>> {
        let lessons = self.lessons.iter();
        lessons
            .map(|(&slot, lesson)| {
                let key = Target::published(slot);
                let session = Session {
                    reference: self.reference(key),
                    source: Some(lesson),
                    shown: lesson.clone().display(),
                };
                (key, session)
            })
            .collect()
    }

    /// Puts each of the person's changes on the lesson it names, and lists
    /// those that wait for them.
    fn apply_changes<'a>(
        &'a self,
        user: &UserEdits,
        visible: &mut BTreeMap<Target, Session<'a>>,
        conflicts: &mut Vec<Conflict>,
    ) -> Checked<()> {
        let mut claims = BTreeMap::<Slot, usize>::new();
        for &key in user.changes.keys().filter(|k| !k.added) {
            *claims.entry(self.target_of(key)).or_default() += 1;
        }
        let Collisions { blocked, displaced } = self.collisions(user)?;
        let mut yielded = BTreeSet::new();
        for (&key, d) in &user.changes {
            let at = self.named(key);
            // Converted on devices whose meetings placed it on different
            // lessons, and never placed by the person: theirs to decide.
            let unsure = user.placed.get(&key).is_some_and(|lessons| {
                let named: BTreeSet<Slot> = lessons.iter().map(|at| self.target_of(*at)).collect();
                named.len() > 1
            });
            if unsure || !key.added && claims.get(&at.slot) != Some(&1) {
                conflicts.push(self.review(user, key, d, Issue::Ambiguous)?);
                continue;
            }
            if blocked.contains(&key) {
                conflicts.push(self.review(user, key, d, Issue::Occupied)?);
                continue;
            }
            let Some(lesson) = self.baseline(key, d, user, conflicts)? else {
                continue;
            };
            if d.hidden() {
                visible.remove(&at);
                continue;
            }
            let changed = fields(d, &lesson);
            if !changed.is_empty() {
                conflicts.push(self.review(user, key, d, Issue::Fields(changed))?);
            }
            let session = Session {
                reference: self.reference(key),
                source: self.get(at.slot).filter(|_| !key.added),
                shown: d.apply(lesson).display(),
            };
            visible.insert(at, session);
            yielded.extend(displaced.get(&key).into_iter().flatten().copied());
        }
        for slot in yielded {
            visible.remove(&Target::published(slot));
        }
        Ok(())
    }

    /// Fields a source disagrees with itself on wait for the person, unless
    /// they already gave their own value.
    fn ask_unsettled(
        &self,
        user: &UserEdits,
        visible: &BTreeMap<Target, Session<'_>>,
        conflicts: &mut Vec<Conflict>,
    ) -> Checked<()> {
        for (&identity, fields) in &self.unsettled {
            let key = Target::published(identity);
            let d = self.change_of(user, identity).cloned().unwrap_or_default();
            let open = fields.iter().filter(|field| !d.has_unit(field.name()));
            let open: BTreeSet<Field> = open.copied().collect();
            if !open.is_empty() && visible.contains_key(&key) {
                conflicts.push(self.review(user, key, &d, Issue::Unsettled(open))?);
            }
        }
        Ok(())
    }
}
