//! User writes. A draft records only the controls the user touched. A caller
//! previews the returned value with Base::resolve and commits that very value.
use super::*;

use crate::layered::{against, apply_edit, rebase, stale};

/// When a record's field was last written: the hybrid logical clock of
/// `merge::edit_history` (milliseconds, the revision a version without the
/// clock wrote, the device). Later is greater.
#[derive(Clone, Debug, Default, PartialEq, Eq, Ord, PartialOrd)]
pub struct Stamp(pub i64, pub u64, pub String);

/// One record of the person's changes (slotledger `ftq4h5`): its own id, the
/// lesson it changes, and its values with the time each was written. A unit
/// the record names in `written` but holds no value for was cleared then; a
/// unit it neither holds nor names says nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub target: Target,
    pub delta: Delta,
    pub at: Stamp,
    pub written: BTreeMap<String, Stamp>,
    /// The lessons the conversion of the old format placed the record on,
    /// one per device that converted it (slotledger `7crxyp`). More than one,
    /// with a lesson the person never chose, leaves the choice to them.
    pub placed: BTreeSet<Target>,
}

impl Record {
    fn stamp(&self, unit: &str) -> Option<&Stamp> {
        self.written
            .get(unit)
            .or_else(|| self.delta.has_unit(unit).then_some(&self.at))
    }
}

/// Reads and writes must agree about the record that last set or cleared a field.
fn winner<'a>(
    records: impl IntoIterator<Item = (&'a String, &'a Record)>,
    unit: &str,
) -> Option<(&'a String, &'a Record)> {
    records
        .into_iter()
        .filter_map(|(id, record)| Some(((record.stamp(unit)?, id), record)))
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|((_, id), record)| (id, record))
}

/// The person's layer of one course: their records, and what they say about
/// each lesson, field by field from the latest record that wrote it. Two
/// layers are equal when they say the same: a preview's draft ids and times
/// are not the stored ones.
#[derive(Clone, Debug)]
pub struct UserEdits {
    pub(crate) course: String,
    pub(crate) records: BTreeMap<String, Record>,
    pub(crate) changes: BTreeMap<Target, Delta>,
    /// The lessons the conversion placed a change on, by the change, where
    /// devices placed it more than once and the person has not chosen.
    pub(crate) placed: BTreeMap<Target, BTreeSet<Target>>,
}

impl PartialEq for UserEdits {
    fn eq(&self, other: &Self) -> bool {
        self.course == other.course && self.changes == other.changes
    }
}
impl Eq for UserEdits {}

/// The id a record gets until the store writes it and gives it its own.
const DRAFT_ID: &str = "draft:";

#[derive(Clone, Debug)]
pub struct Form {
    reference: EditRef,
    previous: Delta,
    seen: Lesson,
    nearby: Neighbours,
    added: bool,
}

#[derive(Clone, Debug)]
pub enum Decision {
    Follow(Field),
    Keep(Field),
    /// An explicit user selection. Other candidates are only suggestions.
    Attach(Slot),
    /// Keep the detached lesson as personal data.
    Personal(Lesson),
    Discard,
}

impl UserEdits {
    pub fn empty(course: &str) -> Self {
        Self {
            course: course.into(),
            records: BTreeMap::new(),
            changes: BTreeMap::new(),
            placed: BTreeMap::new(),
        }
    }

    /// The layer the person's `records` make.
    pub fn from_records(course: &str, records: BTreeMap<String, Record>) -> Self {
        let mut user = Self {
            course: course.into(),
            records,
            changes: BTreeMap::new(),
            placed: BTreeMap::new(),
        };
        user.settle();
        user
    }

    /// Works out what the records say about each lesson: each unit from the
    /// record that wrote it last; the record id breaks a tie. A lesson of the
    /// person's own is there while a record says they added it: what another
    /// record holds of it alone, once that is removed, says nothing.
    fn settle(&mut self) {
        let mut by_target = BTreeMap::<Target, Vec<(&String, &Record)>>::new();
        for (id, record) in &self.records {
            by_target
                .entry(record.target)
                .or_default()
                .push((id, record));
        }
        self.changes = by_target
            .into_iter()
            .filter_map(|(target, records)| {
                let mut d = Delta::default();
                for unit in Delta::units() {
                    let latest = winner(records.iter().copied(), unit);
                    if let Some((_, record)) = latest {
                        d.copy_unit(unit, &record.delta);
                    }
                }
                (d.active() && (!target.added || d.added())).then_some((target, d))
            })
            .collect();
        self.placed = BTreeMap::new();
        for record in self.records.values() {
            let worked_out = record
                .written
                .get("target")
                .is_some_and(|at| crate::workspace::fields::by_conversion(&at.2));
            if worked_out && record.placed.len() > 1 && self.changes.contains_key(&record.target) {
                let held = self.placed.entry(record.target).or_default();
                held.extend(record.placed.iter().copied());
            }
        }
    }

    /// The layer of the records whose lesson `keep` names.
    pub(crate) fn within(&self, keep: impl Fn(&Target) -> bool) -> Self {
        let records = self
            .records
            .iter()
            .filter(|(_, record)| keep(&record.target))
            .map(|(id, record)| (id.clone(), record.clone()))
            .collect();
        Self::from_records(&self.course, records)
    }

    pub fn is_empty(&self) -> bool {
        self.changes.is_empty()
    }
    pub fn course(&self) -> &str {
        &self.course
    }
    pub fn len(&self) -> usize {
        self.changes.len()
    }
    pub fn records(&self) -> &BTreeMap<String, Record> {
        &self.records
    }
    /// The slots the person changed, each where they made the change.
    pub fn slots(&self) -> impl Iterator<Item = Slot> + '_ {
        self.changes.keys().map(|key| key.slot)
    }

    /// The person's word on `target` becomes `delta`, unit by unit where it
    /// differs from what the lesson shows. Set a value on the record that
    /// last set or cleared the unit, falling back to the latest record for
    /// the lesson or a new one. Clear every record holding it so no older
    /// value comes back, whichever record's copy arrives later. A unit the
    /// person left alone is not written again. With nothing left to say, the
    /// lesson's records go.
    pub(crate) fn put(&self, target: Target, delta: Delta) -> Self {
        self.put_deciding(target, delta, &BTreeSet::new())
    }

    /// [`Self::put`], where the units `decided` are written whether or not
    /// they differ: a choice of the lesson a change names decides them along
    /// with it, so a copy where another choice decided them merges as one
    /// choice, the later. A decided unit no record holds is written cleared.
    fn put_deciding(&self, target: Target, delta: Delta, decided: &BTreeSet<&str>) -> Self {
        let mut next = self.clone();
        let mine: Vec<String> = self
            .records
            .iter()
            .filter(|(_, record)| record.target == target)
            .map(|(id, _)| id.clone())
            .collect();
        if !delta.active() {
            for id in &mine {
                next.records.remove(id);
            }
            next.settle();
            return next;
        }
        let shown = self.changes.get(&target).cloned().unwrap_or_default();
        let now = Stamp(
            self.records
                .values()
                .flat_map(|record| record.written.values().chain([&record.at]))
                .map(|stamp| stamp.0)
                .max()
                .unwrap_or_default()
                + 1,
            0,
            String::new(),
        );
        let home = mine
            .iter()
            .max_by_key(|id| (&self.records[*id].at, *id))
            .cloned()
            .unwrap_or_else(|| {
                let drafts = self.records.keys().filter(|id| id.starts_with(DRAFT_ID));
                format!("{DRAFT_ID}{}", drafts.count())
            });
        let mut touched = BTreeSet::new();
        for unit in Delta::units() {
            let mut wanted = Delta::default();
            wanted.copy_unit(unit, &delta);
            let mut was = Delta::default();
            was.copy_unit(unit, &shown);
            if wanted == was && !decided.contains(unit) {
                continue;
            }
            // Whether the lesson is the person's own decides whether each
            // of its records can be read with its target: a choice writes it
            // to every record it moves, so no record is left holding the
            // other choice's.
            let writers: Vec<String> = if unit == "presence" && decided.contains(unit) {
                if mine.is_empty() {
                    vec![home.clone()]
                } else {
                    mine.clone()
                }
            } else if delta.has_unit(unit) {
                let showing = winner(mine.iter().map(|id| (id, &self.records[id])), unit)
                    .map(|(id, _)| id.clone());
                vec![showing.unwrap_or_else(|| home.clone())]
            } else {
                let holders: Vec<String> = mine
                    .iter()
                    .filter(|id| self.records[*id].delta.has_unit(unit))
                    .cloned()
                    .collect();
                if holders.is_empty() && decided.contains(unit) {
                    vec![home.clone()]
                } else {
                    holders
                }
            };
            for id in writers {
                let record = next.records.entry(id.clone()).or_insert_with(|| Record {
                    target,
                    delta: Delta::default(),
                    at: now.clone(),
                    written: BTreeMap::new(),
                    placed: BTreeSet::new(),
                });
                record.delta.copy_unit(unit, &delta);
                record.written.insert(unit.into(), now.clone());
                touched.insert(id);
            }
        }
        for id in touched {
            if let Some(record) = next.records.get_mut(&id) {
                record.at = now.clone();
            }
        }
        next.settle();
        next
    }

    /// Make one unpublished value. Another user field may have changed since
    /// the form opened. External drift is checked against 'seen' on resolution.
    pub fn change(&self, form: &Form, draft: Draft) -> Checked<Self> {
        let target = form.reference.target();
        let mut d = self.changes.get(&target).cloned().unwrap_or_default();
        if self.course != form.reference.course || d.presence != form.previous.presence {
            return Err(RuleError::conflict("The lesson's visibility changed"));
        }
        if form.added {
            d.presence = Some(Difference {
                base: false,
                mine: true,
            });
        }
        if let Edit::Set(when) = &draft.when {
            when.validate()?;
        }
        apply_edit(
            &mut d.when,
            draft.when.clone(),
            &form.seen.when,
            &form.previous.when,
        )?;
        d.edit_fields(&draft, &form.seen, &form.previous)?;
        d.apply(form.seen.clone()).validate()?;
        d.nearby.get_or_insert(form.nearby);
        // A deleted addition can leave dependent records without presence.
        // A new addition must never adopt their id or revive their fields.
        if form.added && self.records.values().any(|r| r.target == target) {
            return Ok(self.within(|at| *at != target).put(target, d));
        }
        Ok(self.put(target, d))
    }

    /// Hiding an existing lesson leaves its other changes intact. Removing
    /// one's own extra lesson reverses its addition, including dependent fields.
    pub fn hide(&self, form: &Form) -> Checked<Self> {
        let target = form.reference.target();
        let mut d = self.changes.get(&target).cloned().unwrap_or_default();
        if self.course != form.reference.course || d != form.previous || form.added {
            return Err(RuleError::conflict("Reopen this lesson before removing it"));
        }
        if d.added() {
            return Ok(self.put(target, Delta::default()));
        }
        d.presence = Some(Difference {
            base: true,
            mine: false,
        });
        d.nearby.get_or_insert(form.nearby);
        Ok(self.put(target, d))
    }

    /// An undo receipt is the pair of values on either side of a commit.
    /// Puts back the records of each lesson the commit changed. Refuse to
    /// roll a subsequent change to an affected lesson back with it.
    pub fn undo(&self, before: &Self, after: &Self) -> Checked<Self> {
        if self.course != before.course || self.course != after.course {
            return Err(RuleError::conflict("Different offering"));
        }
        let mut next = self.clone();
        for target in before
            .changes
            .keys()
            .chain(after.changes.keys())
            .collect::<BTreeSet<_>>()
        {
            if before.changes.get(target) == after.changes.get(target) {
                continue;
            }
            if self.changes.get(target) != after.changes.get(target) {
                return Err(RuleError::conflict("Undo would replace a newer edit"));
            }
            next.records.retain(|_, record| record.target != *target);
            next.records.extend(
                before
                    .records
                    .iter()
                    .filter(|(_, record)| record.target == *target)
                    .map(|(id, record)| (id.clone(), record.clone())),
            );
        }
        next.settle();
        Ok(next)
    }
}

impl Base {
    pub fn open(&self, user: &UserEdits, reference: &EditRef) -> Checked<Form> {
        self.check(user)?;
        let key = reference.target();
        let at = key.slot;
        let previous = user.changes.get(&key).cloned().unwrap_or_default();
        if self.availability != Availability::Complete
            || reference.course != self.course
            || previous.hidden()
        {
            return Err(RuleError::conflict(
                "An unambiguous live lesson is required",
            ));
        }
        if key.added {
            if !previous.added() {
                return Err(RuleError::conflict("Lesson disappeared"));
            }
            let to = at;
            return Ok(Form {
                reference: reference.clone(),
                previous,
                seen: Lesson::empty(to),
                nearby: self.neighbours(to)?,
                added: false,
            });
        }
        let to = self.canonical(at);
        if user
            .changes
            .keys()
            .any(|k| *k != key && !k.added && self.canonical(k.slot) == to)
        {
            return Err(RuleError::conflict(
                "An unambiguous live lesson is required",
            ));
        }
        let seen = self
            .get(to)
            .cloned()
            .ok_or_else(|| RuleError::conflict("Lesson disappeared"))?;
        Ok(Form {
            reference: reference.clone(),
            previous,
            seen,
            nearby: self.neighbours(to)?,
            added: false,
        })
    }

    /// A lesson the person adds at `at`. Refused where the course already has
    /// a lesson there that takes place for them; one that does not (cancelled,
    /// hidden, moved away) leaves the slot free (kgtded).
    pub fn extra(&self, user: &UserEdits, at: Slot) -> Checked<Form> {
        self.check(user)?;
        let span = at.span(&self.clock)?;
        let held_here = self.timeline.values().any(|&s| {
            self.standing(s, user).is_some_and(|(shown, held)| {
                held && shown
                    .when
                    .span(&self.clock)
                    .is_ok_and(|other| overlaps(span, other))
            })
        });
        let key = Target {
            slot: at,
            added: true,
        };
        if self.availability != Availability::Complete
            || held_here
            || user.changes.contains_key(&key)
        {
            return Err(RuleError::conflict(
                "Already present, hidden, or incomplete",
            ));
        }
        Ok(Form {
            reference: EditRef {
                course: self.course.clone(),
                original: at,
                added: true,
            },
            previous: Delta::default(),
            seen: Lesson::empty(at),
            nearby: self.neighbours(at)?,
            added: true,
        })
    }
}

impl Delta {
    fn attached(mut self, to: &Lesson) -> Self {
        if self.added() {
            self.presence = None;
        }
        rebase(&mut self.when, &to.when);
        self.rebase_fields(to);
        self
    }

    fn personal(original: Slot, lesson: Lesson) -> Self {
        let mut d = Self {
            presence: against(false, true),
            when: against(original, lesson.when),
            ..Self::default()
        };
        d.own_fields(lesson);
        d
    }
}

impl Form {
    /// The form as if it was opened when the lesson's published room was
    /// `room`: a room the school changed since is the person's to decide.
    pub(crate) fn seeing_room(mut self, room: &str) -> Self {
        // A lesson the person added has no published room, whatever its
        // block showed.
        if !self.reference.added {
            self.seen.room = Some(room.to_owned());
        }
        self
    }
}

impl Conflict {
    /// What the person's change makes of the lesson, as one of their own
    /// (`Decision::Personal`): their values over the lesson there now, or
    /// over an empty one where it was.
    pub fn as_own(&self) -> Lesson {
        let basis = self
            .current
            .clone()
            .unwrap_or_else(|| Lesson::empty(self.reference.original));
        self.prior.apply(basis)
    }

    fn field_decision(&self, observed: &Self, field: Field, keep: bool) -> Checked<Delta> {
        let mut d = self.prior.clone();
        let old = &observed.prior;
        if !keep
            && field == Field::When
            && d.when.is_some()
            && matches!(self.issue, Issue::Missing | Issue::Occupied)
        {
            if d.when != old.when || self.issue != observed.issue {
                return Err(stale());
            }
            d.when = None;
            return Ok(d);
        }
        for issue in [&observed.issue, &self.issue] {
            if !matches!(issue, Issue::Fields(set) if set.contains(&field)) {
                return Err(stale());
            }
        }
        let a = observed.current.as_ref().ok_or_else(stale)?;
        let b = self.current.as_ref().ok_or_else(stale)?;
        match field {
            Field::When => crate::layered::choose(&mut d.when, &old.when, &a.when, &b.when, keep)?,
            field => d.choose_field(field, old, a, b, keep).ok_or_else(stale)??,
        }
        Ok(d)
    }

    fn choice(&self, observed: &Self, slot: Slot) -> Checked<&Lesson> {
        let seen = observed
            .candidates
            .iter()
            .find(|l| l.when == slot)
            .ok_or_else(stale)?;
        let current = self
            .candidates
            .iter()
            .find(|l| l.when == slot)
            .ok_or_else(stale)?;
        let d = &self.prior;
        if d.fields_drifted(seen, current) {
            return Err(stale());
        }
        Ok(current)
    }
}

impl Base {
    /// A dialog may stay open across a refresh. Compare only the facts
    /// actually decided on. A different neighbour cannot void that decision.
    pub fn decide(
        &self,
        user: &UserEdits,
        observed: &Conflict,
        decision: Decision,
    ) -> Checked<UserEdits> {
        self.check(user)?;
        let fresh = self
            .resolve(user)?
            .conflicts
            .into_iter()
            .find(|c| c.reference == observed.reference)
            .ok_or_else(stale)?;
        let key = fresh.reference.target();
        let at = key.slot;
        let old = &observed.prior;
        let mut d = fresh.prior.clone();
        if d.presence != old.presence {
            return Err(stale());
        }
        match decision {
            Decision::Follow(field) | Decision::Keep(field) => {
                d = fresh.field_decision(observed, field, matches!(decision, Decision::Keep(_)))?;
            }
            Decision::Attach(slot) => return self.attach(user, &fresh, observed, slot),
            Decision::Personal(lesson) => {
                if d != *old
                    || !matches!(fresh.issue, Issue::Missing)
                    || fresh.issue != observed.issue
                {
                    return Err(stale());
                }
                lesson.validate()?;
                // The missing lesson becomes one the person added: the
                // change's records now name it, with its fields as theirs.
                let mine = Target {
                    slot: at,
                    added: true,
                };
                return self.relocate(user, key, mine, Delta::personal(at, lesson));
            }
            Decision::Discard => {
                if d != *old || fresh.current != observed.current || fresh.issue != observed.issue {
                    return Err(stale());
                }
                d = Delta::default();
            }
        }
        Ok(user.put(key, d))
    }

    /// Leaves among the lessons a waiting change may go to only those the
    /// person can attach it to now, and the suggestion only where it is one
    /// of them: a review offers what `decide` accepts, read from the same
    /// layer.
    pub fn offer(&self, user: &UserEdits, conflict: &mut Conflict) {
        // The conflict was read from `user` a moment ago: it is the fresh
        // one `decide` would find.
        let fits = |slot: Slot| self.attach(user, conflict, conflict, slot).is_ok();
        let kept: Vec<Lesson> = conflict
            .candidates
            .iter()
            .filter(|lesson| fits(lesson.when))
            .cloned()
            .collect();
        conflict.suggested = conflict
            .suggested
            .filter(|slot| kept.iter().any(|lesson| lesson.when == *slot));
        conflict.candidates = kept;
    }

    /// Attaching the change `fresh` reads, as `observed` showed it, to the
    /// candidate at `slot`.
    fn attach(
        &self,
        user: &UserEdits,
        fresh: &Conflict,
        observed: &Conflict,
        slot: Slot,
    ) -> Checked<UserEdits> {
        let mut d = fresh.prior.clone();
        if d != observed.prior || fresh.issue != observed.issue {
            return Err(stale());
        }
        let chosen = fresh.choice(observed, slot)?;
        let from = fresh.reference.target();
        let to = Target {
            slot: chosen.when,
            added: fresh.issue.chooses_addition(from),
        };
        if to.added {
            // Only the original time changes. The mark, room and presence
            // are still the person's own, even when they match the preview.
            rebase(&mut d.when, &to.slot);
        } else {
            d = d.attached(chosen);
        }
        self.relocate(user, from, to, d)
    }

    /// The person's change to `from` moved to the lesson `to`, by their own
    /// choice: from then on its records name `to`, so a lesson the school
    /// later publishes where it was is another lesson. Refused, keeping
    /// every change as it is, where another change already names a lesson
    /// there, or, for one of their own, where adding one there is refused
    /// (`Base::extra`).
    fn relocate(
        &self,
        user: &UserEdits,
        from: Target,
        to: Target,
        mut d: Delta,
    ) -> Checked<UserEdits> {
        let left = user.put(from, Delta::default());
        if to.added {
            d.nearby = Some(self.extra(&left, to.slot)?.nearby);
        } else {
            let taken = left
                .changes
                .keys()
                .any(|k| !k.added && self.canonical(k.slot) == self.canonical(to.slot));
            if taken {
                return Err(RuleError::conflict(
                    "Another change already names that lesson",
                ));
            }
            d.nearby = Some(self.neighbours(to.slot)?);
        }
        // The change keeps its records and ids: moving it is a write of its
        // target, so another device's edit to it, or its own later choice,
        // merges into the same records by the newer write. The choice
        // decides with the target what it makes of the lesson there: whether
        // it is theirs, its time, its neighbours, and each field the change
        // held or now holds, rebased on the lesson chosen. A field it never
        // held is left to whoever wrote it: a quiz marked on another device
        // goes with the change wherever it is attached.
        let held = user.changes.get(&from).cloned().unwrap_or_default();
        let decided: BTreeSet<&str> = Delta::units()
            .filter(|unit| {
                matches!(*unit, "presence" | "when" | "nearby")
                    || held.has_unit(unit)
                    || d.has_unit(unit)
            })
            .collect();
        let mut moved = user.clone();
        for record in moved.records.values_mut() {
            if record.target == from {
                record.target = to;
            }
        }
        moved.settle();
        let mut next = moved.put_deciding(to, d, &decided);
        // The lesson is the person's choice now, the one the conversion
        // worked out included: written with the choice.
        for record in next.records.values_mut() {
            if record.target == to {
                record.written.insert("target".into(), record.at.clone());
            }
        }
        next.settle();
        if self
            .resolve(&next)?
            .conflicts
            .iter()
            .any(|c| c.reference.target() == to)
        {
            return Err(RuleError::conflict("The chosen time is occupied"));
        }
        Ok(next)
    }
}
