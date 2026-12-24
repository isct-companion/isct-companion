//! User writes. A draft records only the controls the user touched. A caller
//! previews the returned value with Base::resolve and commits that very value.
use super::*;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Edit<T> {
    #[default]
    Leave,
    Set(T),
    Follow,
}

#[derive(Clone, Debug, Default)]
pub struct Draft {
    pub room: Edit<Option<String>>,
    pub mark: Edit<SessionMark>,
    pub when: Edit<Slot>,
    pub title: Edit<Option<String>>,
    pub exam: Edit<Option<Exam>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserEdits {
    pub(super) course: String,
    pub(super) changes: BTreeMap<Slot, Delta>,
}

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
    Later,
    Follow(Field),
    Keep(Field),
    /// An explicit user selection. Other candidates are only suggestions.
    Attach(Slot),
    /// Attach to the observed lesson and choose a time in one commit.
    Retime {
        target: Slot,
        desired: Slot,
    },
    /// Keep the detached lesson as personal data.
    Personal(Lesson),
    Discard,
}

fn apply<T: Eq + Clone>(
    value: &mut Option<Difference<T>>,
    edit: Edit<T>,
    seen: &T,
    previous: &Option<Difference<T>>,
) -> Checked<()> {
    if edit == Edit::Leave {
        return Ok(());
    }
    if value != previous {
        return Err(RuleError::conflict(
            "The edited field changed on another device",
        ));
    }
    *value = match edit {
        Edit::Set(mine) if &mine != seen => Some(Difference {
            base: seen.clone(),
            mine,
        }),
        _ => None,
    };
    Ok(())
}

impl UserEdits {
    pub fn empty(course: &str) -> Self {
        Self {
            course: course.into(),
            changes: BTreeMap::new(),
        }
    }
    pub fn is_empty(&self) -> bool {
        self.changes.is_empty()
    }
    pub fn len(&self) -> usize {
        self.changes.len()
    }
    /// The slots the person changed, each where they made the change.
    pub fn slots(&self) -> impl Iterator<Item = Slot> + '_ {
        self.changes.iter().map(|(&key, d)| d.bound(key))
    }
    fn replace(&self, original: Slot, delta: Delta) -> Self {
        let mut next = self.clone();
        if delta.active() {
            next.changes.insert(original, delta);
        } else {
            next.changes.remove(&original);
        }
        next
    }

    /// Make one unpublished value. Another user field may have changed since
    /// the form opened. External drift is checked against 'seen' on resolution.
    pub fn change(&self, form: &Form, draft: Draft) -> Checked<Self> {
        let at = form.reference.original;
        let mut d = self.changes.get(&at).cloned().unwrap_or_default();
        if self.course != form.reference.course
            || d.binding != form.previous.binding
            || d.presence != form.previous.presence
        {
            return Err(RuleError::conflict(
                "The lesson binding or visibility changed",
            ));
        }
        if form.added {
            d.presence = Some(Difference {
                base: false,
                mine: true,
            });
        }
        if let Edit::Set(when) = draft.when {
            when.validate()?;
        }
        apply(
            &mut d.when,
            draft.when,
            &form.seen.when,
            &form.previous.when,
        )?;
        apply(
            &mut d.room,
            draft.room,
            &form.seen.room,
            &form.previous.room,
        )?;
        apply(
            &mut d.mark,
            draft.mark,
            &form.seen.mark,
            &form.previous.mark,
        )?;
        apply(
            &mut d.exam,
            draft.exam,
            &form.seen.exam,
            &form.previous.exam,
        )?;
        d.apply(form.seen.clone()).validate()?;
        apply(
            &mut d.title,
            draft.title,
            &form.seen.title,
            &form.previous.title,
        )?;
        d.nearby.get_or_insert(form.nearby);
        Ok(self.replace(at, d))
    }

    /// Hiding an existing lesson leaves its other changes intact. Removing
    /// one's own extra lesson reverses its addition, including dependent fields.
    pub fn hide(&self, form: &Form) -> Checked<Self> {
        let at = form.reference.original;
        let mut d = self.changes.get(&at).cloned().unwrap_or_default();
        if self.course != form.reference.course || d != form.previous || form.added {
            return Err(RuleError::conflict("Reopen this lesson before removing it"));
        }
        if d.added() {
            return Ok(self.replace(at, Delta::default()));
        }
        d.presence = Some(Difference {
            base: true,
            mine: false,
        });
        d.nearby.get_or_insert(form.nearby);
        Ok(self.replace(at, d))
    }

    pub fn restore(&self, reference: &EditRef) -> Checked<Self> {
        let mut d = self
            .changes
            .get(&reference.original)
            .cloned()
            .unwrap_or_default();
        if self.course != reference.course || !d.hidden() {
            return Err(RuleError::conflict("No observed removal to restore"));
        }
        d.presence = None;
        Ok(self.replace(reference.original, d))
    }

    /// An undo receipt is the pair of values on either side of a commit.
    /// Refuse to roll a subsequent change to an affected lesson back with it.
    pub fn undo(&self, before: &Self, after: &Self) -> Checked<Self> {
        if self.course != before.course || self.course != after.course {
            return Err(RuleError::conflict("Different offering"));
        }
        let mut next = self.clone();
        for key in before
            .changes
            .keys()
            .chain(after.changes.keys())
            .collect::<BTreeSet<_>>()
        {
            let previous = before.changes.get(key);
            let written = after.changes.get(key);
            if previous == written {
                continue;
            }
            if self.changes.get(key) != written {
                return Err(RuleError::conflict("Undo would replace a newer edit"));
            }
            if let Some(row) = previous {
                next.changes.insert(*key, row.clone());
            } else {
                next.changes.remove(key);
            }
        }
        Ok(next)
    }
}

impl Base {
    pub fn open(&self, user: &UserEdits, reference: &EditRef) -> Checked<Form> {
        self.check(user)?;
        let at = reference.original;
        let previous = user.changes.get(&at).cloned().unwrap_or_default();
        let to = self.canonical(previous.bound(at));
        if self.availability != Availability::Complete
            || reference.course != self.course
            || self.is_ambiguous(to)
            || previous.hidden()
            || (self.canonical(at) != to && self.get(at).is_some())
            || user
                .changes
                .iter()
                .any(|(&k, v)| k != at && self.canonical(v.bound(k)) == to)
        {
            return Err(RuleError::conflict(
                "An unambiguous live lesson is required",
            ));
        }
        let seen = match self.get(to) {
            Some(_) if previous.added() => return Err(stale()),
            Some(lesson) => lesson.clone(),
            None if previous.added() => Lesson::empty(to),
            _ => return Err(RuleError::conflict("Lesson disappeared")),
        };
        Ok(Form {
            reference: reference.clone(),
            previous,
            seen,
            nearby: self.neighbours(to)?,
            added: false,
        })
    }

    pub fn extra(&self, user: &UserEdits, at: Slot) -> Checked<Form> {
        self.check(user)?;
        if self.availability != Availability::Complete
            || self.get(at).is_some()
            || self.is_ambiguous(at)
            || user.changes.contains_key(&at)
        {
            return Err(RuleError::conflict(
                "Already present, hidden, or incomplete",
            ));
        }
        Ok(Form {
            reference: EditRef {
                course: self.course.clone(),
                original: at,
            },
            previous: Delta::default(),
            seen: Lesson::empty(at),
            nearby: self.neighbours(at)?,
            added: true,
        })
    }
}

fn against<T: Eq>(base: T, mine: T) -> Option<Difference<T>> {
    (mine != base).then_some(Difference { base, mine })
}

fn rebase<T: Eq + Clone>(d: &mut Option<Difference<T>>, base: &T) {
    *d = d.take().and_then(|d| against(base.clone(), d.mine));
}

impl Delta {
    fn attached(mut self, to: &Lesson) -> Self {
        if self.added() {
            self.presence = None;
        }
        rebase(&mut self.when, &to.when);
        rebase(&mut self.room, &to.room);
        rebase(&mut self.mark, &to.mark);
        rebase(&mut self.exam, &to.exam);
        rebase(&mut self.title, &to.title);
        self
    }

    fn personal(original: Slot, lesson: Lesson) -> Self {
        Self {
            presence: against(false, true),
            room: against(None, lesson.room),
            title: against(None, lesson.title),
            exam: against(None, lesson.exam),
            mark: against(SessionMark::Class, lesson.mark),
            when: against(original, lesson.when),
            ..Self::default()
        }
    }
}

fn choose<T: Clone + Eq>(
    d: &mut Option<Difference<T>>,
    prior: &Option<Difference<T>>,
    seen: &T,
    latest: &T,
    keep: bool,
) -> Checked<()> {
    if d != prior || seen != latest {
        return Err(stale());
    }
    if keep {
        rebase(d, latest);
    } else {
        *d = None;
    }
    Ok(())
}

fn stale() -> RuleError {
    RuleError::conflict("Review the updated lesson before deciding")
}

impl Conflict {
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
            Field::Room => choose(&mut d.room, &old.room, &a.room, &b.room, keep)?,
            Field::Mark => choose(&mut d.mark, &old.mark, &a.mark, &b.mark, keep)?,
            Field::When => choose(&mut d.when, &old.when, &a.when, &b.when, keep)?,
            Field::Title => choose(&mut d.title, &old.title, &a.title, &b.title, keep)?,
            Field::Exam => choose(&mut d.exam, &old.exam, &a.exam, &b.exam, keep)?,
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
        if (d.room.is_some() && seen.room != current.room)
            || (d.mark.is_some() && seen.mark != current.mark)
            || (d.exam.is_some() && seen.exam != current.exam)
            || (d.title.is_some() && seen.title != current.title)
        {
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
        if matches!(decision, Decision::Later) {
            return Ok(user.clone());
        }
        let fresh = self
            .resolve(user)?
            .conflicts
            .into_iter()
            .find(|c| c.reference == observed.reference)
            .ok_or_else(stale)?;
        let at = fresh.reference.original;
        let old = &observed.prior;
        let mut d = fresh.prior.clone();
        if d.binding != old.binding || d.presence != old.presence {
            return Err(stale());
        }
        let validate_target = matches!(
            decision,
            Decision::Attach(_) | Decision::Personal(_) | Decision::Retime { .. }
        );
        match decision {
            Decision::Follow(field) | Decision::Keep(field) => {
                d = fresh.field_decision(observed, field, matches!(decision, Decision::Keep(_)))?;
            }
            Decision::Attach(slot) | Decision::Retime { target: slot, .. } => {
                if d != *old || fresh.issue != observed.issue {
                    return Err(stale());
                }
                let chosen = fresh.choice(observed, slot)?;
                if user
                    .changes
                    .iter()
                    .any(|(&k, v)| k != at && self.canonical(v.bound(k)) == self.canonical(slot))
                {
                    return Err(stale());
                }
                d = d.attached(chosen);
                if let Decision::Retime { desired, .. } = decision {
                    desired.validate()?;
                    d.when = against(slot, desired);
                }
                d.binding = (slot != at).then_some(slot);
                d.nearby = Some(self.neighbours(slot)?);
            }
            Decision::Personal(lesson) => {
                if d != *old
                    || !matches!(fresh.issue, Issue::Missing)
                    || fresh.issue != observed.issue
                {
                    return Err(stale());
                }
                lesson.validate()?;
                d = Delta::personal(at, lesson);
                d.nearby = Some(self.neighbours(at)?);
            }
            Decision::Discard => {
                if d != *old || fresh.current != observed.current || fresh.issue != observed.issue {
                    return Err(stale());
                }
                d = Delta::default();
            }
            Decision::Later => return Ok(user.clone()),
        }
        let next = user.replace(at, d);
        if validate_target
            && self
                .resolve(&next)?
                .conflicts
                .iter()
                .any(|c| c.reference == observed.reference)
        {
            return Err(RuleError::conflict(
                "The chosen time or binding is occupied",
            ));
        }
        Ok(next)
    }
}

impl Form {
    pub(super) fn historical(
        course: &str,
        seen: Lesson,
        before: Option<Slot>,
        after: Option<Slot>,
    ) -> Self {
        Self {
            reference: EditRef {
                course: course.into(),
                original: seen.when,
            },
            previous: Delta::default(),
            seen,
            nearby: Neighbours { before, after },
            added: false,
        }
    }
    pub(super) fn with_edits(&self, user: &UserEdits) -> Self {
        Self {
            previous: user
                .changes
                .get(&self.reference.original)
                .cloned()
                .unwrap_or_default(),
            ..self.clone()
        }
    }
}
