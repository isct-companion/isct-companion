//! What is due and in which order. Pure over the stored facts ([`Inputs`]),
//! the shell's facts ([`Facts`]) and the school sessions' credential facts
//! ([`Credentials`]), so the rules can be read (and tested) without a runner.
use super::{
    freshness,
    holds::{Credentials, Facts, Held, Holds},
    inputs::Inputs,
    intents::View,
    keys::{
        can_run_in_background, course_keys, kyomu_keys, lms_all, missing_prerequisite, read,
        read_beside, shows_run, view_keys, Lane, Rule,
    },
};
use crate::engine::{Depth, Priority, Tier};
use app_rules::freshness::{
    lms::{current_lms_term, lms_course_term},
    reference, Dataset, Due, Key, KeyState, Term,
};
use app_school::session::auth::SchoolAuthProfile;
use app_school::session::AccountWait;
use chrono::{DateTime, Duration, Utc};
use std::{
    cmp::Reverse,
    collections::{BTreeMap, HashMap, HashSet},
};

/// The run a key is shown in: one dataset, narrowed to a page by `scope`,
/// and for LMS courses split into the current term and earlier ones.
#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub(crate) struct Group {
    pub(crate) dataset: Dataset,
    pub(crate) scope: Option<String>,
    pub(crate) term: Option<&'static str>,
}

/// What is stored of a due key; a missing one is leased first within a
/// priority.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub(crate) enum Stored {
    Missing,
    Stale,
}

impl Stored {
    fn of(state: Option<&KeyState>) -> Self {
        match state.and_then(|state| state.fetched_at) {
            Some(_) => Self::Stale,
            None => Self::Missing,
        }
    }
}

/// One due key, ready to lease unless `held`.
#[derive(Clone, Debug)]
pub(crate) struct Candidate {
    pub(crate) key: Key,
    pub(crate) lane: Lane,
    pub(crate) tier: Tier,
    /// Its place in the list of the page that shows it; within a tier and
    /// priority the page's order wins over the key's name.
    pub(crate) order: usize,
    pub(crate) priority: Priority,
    pub(crate) stored: Stored,
    pub(crate) held: Option<Held>,
    pub(crate) group: Group,
    /// What the key reads, in the person's words, for progress.
    pub(crate) title: Option<String>,
    pub(crate) depth: Depth,
    /// The key its read also writes, in the same operation.
    pub(crate) beside: Option<Key>,
    pub(crate) front_only: bool,
    /// Whether its run is part of the progress the shells show.
    pub(crate) shown: bool,
}

/// How much the rules want a key, and where it shows.
#[derive(Clone, Debug)]
struct Wanted {
    priority: Priority,
    rule: Rule,
    tier: Tier,
    order: usize,
    /// The threshold a visible page renews it at (`freshness::open_threshold`),
    /// the shortest of the pages that show it.
    open: Option<Duration>,
    scope: Option<String>,
}

impl Wanted {
    fn automatic(priority: Priority) -> Self {
        Self {
            priority,
            rule: Rule::Ttl,
            tier: Tier::Automatic,
            order: usize::MAX,
            open: None,
            scope: None,
        }
    }

    /// Several rules wanting one key keep the strongest of each attribute.
    fn join(&mut self, other: Wanted) {
        self.priority = self.priority.max(other.priority);
        self.rule = self.rule.max(other.rule);
        self.tier = self.tier.min(other.tier);
        self.order = self.order.min(other.order);
        self.open = match (self.open, other.open) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        if other.scope.is_some() {
            self.scope = other.scope;
        }
    }
}

/// One wanted key before the rules decide whether it is due.
#[derive(Clone, Debug)]
struct Watch {
    wanted: Wanted,
    term: Term,
    title: Option<String>,
    /// Decided by its dataset's own rules (`ReferenceWatch::due`).
    due: Option<Due>,
}

impl Watch {
    /// How old a key on a visible page may get: the page's threshold, never
    /// beyond its TTL; `None` for a key no page renews, or one never renewed.
    fn open_window(&self, ttl: Option<Duration>) -> Option<Duration> {
        let ttl = ttl?;
        self.wanted.open.map(|open| open.min(ttl))
    }

    /// The run a read of `key` is shown in.
    fn group(&self, key: &Key) -> Group {
        let term = match key.dataset {
            Dataset::LmsCourse | Dataset::LmsAssign if self.term == Term::Current => {
                Some("current")
            }
            Dataset::LmsCourse | Dataset::LmsAssign => Some("past"),
            _ => None,
        };
        Group {
            dataset: key.dataset,
            scope: self.wanted.scope.clone(),
            term,
        }
    }
}

/// The rules over the stored facts, the pages that are open and the keys asked
/// for by hand, each with its scope.
pub(crate) struct Planner<'a> {
    pub(crate) inputs: &'a Inputs,
    pub(crate) opens: &'a [View],
    pub(crate) manual: &'a HashMap<Key, Option<String>>,
    pub(crate) now: DateTime<Utc>,
}

impl Planner<'_> {
    /// Every due key that is not leased, in lease order: by tier (a press,
    /// visible pages, automatic, the catalog), then Interactive first, the
    /// page's own order (what it reads first is what the next read relies on,
    /// `d/cy7j2w`), missing before stale, then dataset and key order.
    /// A key another due key's read reads beside it is left to that read
    /// ([`read_once`]).
    pub(crate) fn plan(
        &self,
        facts: &Facts,
        credentials: &Credentials,
        leased: &HashSet<Key>,
    ) -> Vec<Candidate> {
        let holds = Holds {
            inputs: self.inputs,
            facts,
            credentials,
            now: self.now,
        };
        let mut candidates = Vec::new();
        for (key, watch) in self.watched(facts.presence.foreground) {
            if leased.contains(&key) {
                continue;
            }
            let Some((stored, backoff)) = self.evaluate(&key, &watch) else {
                continue;
            };
            let wanted = &watch.wanted;
            let depth = if wanted.rule == Rule::Manual || stored == Stored::Missing {
                Depth::Full
            } else {
                Depth::Light
            };
            candidates.push(Candidate {
                lane: Lane::of(key.dataset),
                tier: wanted.tier,
                order: wanted.order,
                priority: wanted.priority,
                stored,
                held: holds.hold(&key, wanted.priority, depth).or(backoff),
                group: watch.group(&key),
                title: watch.title,
                depth,
                beside: read_beside(&key),
                front_only: !can_run_in_background(key.dataset),
                shown: shows_run(key.dataset),
                key,
            });
        }
        read_once(&mut candidates);
        candidates.sort_by(|a, b| {
            (a.tier, Reverse(a.priority), a.order, a.stored, &a.key).cmp(&(
                b.tier,
                Reverse(b.priority),
                b.order,
                b.stored,
                &b.key,
            ))
        });
        candidates
    }

    /// When the plan next changes by time alone: the earliest moment a wanted
    /// key that is fresh now goes stale (its TTL, or an open page's threshold),
    /// a backoff ends, or a hold with an end lifts (a paused host, an
    /// account's pause). Keys due now are in the plan already; a hold that
    /// waits for a fact (the network, the person) has no time.
    pub(crate) fn next_due(&self, foreground: bool, plan: &[Candidate]) -> Option<DateTime<Utc>> {
        let watched = self.watched(foreground);
        let fresh = watched
            .iter()
            .filter_map(|(key, watch)| self.goes_stale(key, watch));
        let held = plan
            .iter()
            .filter(|candidate| foreground || !candidate.front_only)
            .filter_map(|candidate| match &candidate.held {
                Some(Held::Backoff { until })
                | Some(Held::HostPaused { until, .. })
                | Some(Held::Account {
                    wait: AccountWait::Paused { until },
                    ..
                }) => Some(*until),
                _ => None,
            });
        fresh.chain(held).min()
    }

    /// When `key`, fresh now, is due again: `None` for one due already.
    fn goes_stale(&self, key: &Key, watch: &Watch) -> Option<DateTime<Utc>> {
        let now = self.now;
        if watch.wanted.rule == Rule::Manual {
            return None;
        }
        let state = self.inputs.states.get(key);
        let backoff = state.and_then(|state| state.next_eligible);
        if let Some(until) = backoff.filter(|until| *until > now) {
            return Some(until);
        }
        if key.dataset == Dataset::Reference {
            let mut references = self.inputs.references.iter();
            return references
                .find(|reference| reference.key == *key)
                .and_then(|reference| reference.stale_at);
        }

        let state = state?;
        let fetched = state.fetched_at?;
        let marked = state.due_marks.iter().find(|at| **at > now).copied();
        let ttl = freshness::ttl(key, watch.term, freshness::busy(Some(state), now));
        let window = watch.open_window(ttl).or(ttl);
        let renewed = window.map(|window| fetched + window).filter(|at| *at > now);
        // A busy key slowing down again makes nothing due: no wake for it.
        [marked, renewed].into_iter().flatten().min()
    }

    /// Whether `key` is due under its rule, and what is stored of it, with a
    /// backoff hold for a visible page's key that failed recently.
    fn evaluate(&self, key: &Key, watch: &Watch) -> Option<(Stored, Option<Held>)> {
        let now = self.now;
        let state = self.inputs.states.get(key);
        let rule = watch.wanted.rule;
        if rule == Rule::Manual {
            return Some((Stored::of(state), None));
        }
        let ttl = freshness::ttl(key, watch.term, freshness::busy(state, now));
        let due = watch
            .due
            .unwrap_or_else(|| app_rules::freshness::due(state, ttl, now));
        match due {
            Due::Missing => Some((Stored::Missing, None)),
            Due::Stale => Some((Stored::Stale, None)),
            Due::BackingOff(until) if rule == Rule::Open => {
                Some((Stored::of(state), Some(Held::Backoff { until })))
            }
            Due::BackingOff(_) => None,
            Due::Fresh => {
                // Something it depends on changed (`d/azfvr2`).
                let marked = state
                    .and_then(|state| state.due_marks.first())
                    .is_some_and(|at| *at <= now);
                let fetched = state.and_then(|state| state.fetched_at);
                let renewed = match (watch.open_window(ttl), fetched) {
                    (Some(threshold), Some(fetched)) => now >= fetched + threshold,
                    _ => false,
                };
                (marked || renewed).then_some((Stored::Stale, None))
            }
        }
    }

    /// Every key some rule wants, with its attributes: automatic keys, open
    /// pages, refresh presses and the prerequisites they pull forward.
    fn watched(&self, foreground: bool) -> BTreeMap<Key, Watch> {
        let mut watched = BTreeMap::new();
        for (key, priority) in self.automatic_keys(foreground) {
            self.want(&mut watched, key, Wanted::automatic(priority));
        }
        for view in self.opens {
            self.want_view(&mut watched, view);
        }
        for (key, scope) in self.manual {
            let wanted = Wanted {
                priority: Priority::Interactive,
                rule: Rule::Manual,
                tier: Tier::Manual,
                order: 0,
                open: None,
                scope: scope.clone(),
            };
            self.want(&mut watched, key.clone(), wanted);
        }
        self.want_prerequisites(&mut watched);
        watched
    }

    fn want_view(&self, watched: &mut BTreeMap<Key, Watch>, view: &View) {
        let (keys, priority, rule) = view_keys(view, self.inputs, self.now);
        for (order, (key, scope)) in keys.into_iter().enumerate() {
            let priority = if self.is_first_read(view, &key) {
                Priority::Interactive
            } else {
                priority
            };
            let open = (rule == Rule::Open).then(|| {
                let busy = freshness::busy(self.inputs.states.get(&key), self.now);
                freshness::open_threshold(view, &key, busy)
            });
            let wanted = Wanted {
                priority,
                rule,
                tier: Tier::Shown,
                order,
                open,
                scope,
            };
            self.want(watched, key, wanted);
        }
    }

    /// A finder shows only what is stored: on a year with nothing stored it is
    /// empty until its catalog lands, so a catalog key never read is read as if
    /// the person asked for it. A stored catalog, however old, keeps the view's
    /// own priority.
    fn is_first_read(&self, view: &View, key: &Key) -> bool {
        matches!(view, View::Finder { .. })
            && key.dataset == Dataset::Reference
            && !read(key, self.inputs)
    }

    /// A key waiting for its prerequisite pulls that forward to its own
    /// priority and place: an open course page reads the enrolment list
    /// first, on any network the page itself may use.
    fn want_prerequisites(&self, watched: &mut BTreeMap<Key, Watch>) {
        let missing = |key: &Key, wanted: &Wanted| {
            let prerequisite = missing_prerequisite(key, self.inputs)?;
            let wanted = Wanted {
                priority: wanted.priority,
                rule: Rule::Ttl,
                tier: wanted.tier,
                order: wanted.order,
                open: None,
                scope: None,
            };
            Some((prerequisite, wanted))
        };
        let mut waiting: Vec<_> = watched
            .iter()
            .filter_map(|(key, watch)| missing(key, &watch.wanted))
            .collect();
        while let Some((key, wanted)) = waiting.pop() {
            waiting.extend(missing(&key, &wanted));
            self.want(watched, key, wanted);
        }
    }

    /// Adds `key` as `wanted`, unless nothing can read it.
    fn want(&self, watched: &mut BTreeMap<Key, Watch>, key: Key, wanted: Wanted) {
        if let Some(existing) = watched.get_mut(&key) {
            existing.wanted.join(wanted);
        } else if let Some(watch) = self.watch(&key, wanted) {
            watched.insert(key, watch);
        }
    }

    /// `None` when nothing can read `key` (a course no longer listed, a
    /// reference kind that is off).
    fn watch(&self, key: &Key, wanted: Wanted) -> Option<Watch> {
        // The demo scene's school rows are seeded and never read again, so no
        // automatic, page or manual read reaches a school account.
        #[cfg(feature = "demo")]
        if super::keys::profile_of(key.dataset).is_some() {
            return None;
        }
        let course = match key.dataset {
            Dataset::LmsCourse | Dataset::LmsAssign => {
                let id: u64 = key.key.parse().ok().filter(|id| *id > 0)?;
                self.inputs.course(id)
            }
            _ => None,
        };
        let listed = read(&Key::lms_enrolment(), self.inputs);
        let term = freshness::term(key, course, listed, self.now)?;
        let mut references = self.inputs.references.iter();
        let reference = references.find(|reference| reference.key == *key);
        let title = match key.dataset {
            Dataset::LmsCourse | Dataset::LmsAssign => course.map(|course| course.title.clone()),
            // Without a reference it is a finder's catalog of a year other
            // than the one viewed (`catalog_keys`): due by its dataset's TTL.
            Dataset::Reference if reference.is_none() && !is_catalog(key) => return None,
            // Their keys are identifiers, not names a person knows.
            Dataset::KyomuPage
            | Dataset::Reference
            | Dataset::LmsHistory
            | Dataset::LmsEnrolment
            | Dataset::LmsDeadlines
            | Dataset::Announcements => None,
        };
        Some(Watch {
            wanted,
            term,
            title,
            due: reference.map(|reference| reference.due),
        })
    }

    /// Keys Core keeps current without being asked, with their priority: an
    /// account's once its credentials are saved, the reference files, and the
    /// announcements while the app is in the foreground: they are only ever
    /// shown there, so a background opportunity never reads them.
    fn automatic_keys(&self, foreground: bool) -> Vec<(Key, Priority)> {
        let inputs = self.inputs;
        let mut keys = Vec::new();
        if foreground {
            keys.push((app_local::store::announcements::key(), Priority::Visible));
        }
        if inputs.configured(SchoolAuthProfile::Science) {
            keys.extend(lms_all().map(|key| (key, Priority::Visible)));
            let current = current_lms_term(self.now);
            for course in &inputs.courses {
                let priority = if lms_course_term(course, current) == Term::Current {
                    Priority::Visible
                } else {
                    Priority::Background
                };
                keys.extend(course_keys(course.id).map(|key| (key, priority)));
            }
            keys.extend(
                self.history_keys()
                    .into_iter()
                    .map(|key| (key, Priority::Background)),
            );
        }
        if inputs.configured(SchoolAuthProfile::TokyoTech) {
            keys.extend(kyomu_keys().into_iter().map(|key| (key, Priority::Visible)));
        }
        // The campus map is read ahead of the other files: the map buttons
        // appear only once it is stored.
        keys.extend(inputs.references.iter().map(|watch| {
            let priority = if reference::raised(&watch.key) {
                Priority::Visible
            } else {
                Priority::Background
            };
            (watch.key.clone(), priority)
        }));
        keys
    }

    /// The months of LMS history the person's courses reach back to.
    fn history_keys(&self) -> Vec<Key> {
        let today = app_rules::workspace::dates::japan_today(self.now);
        let courses = self.inputs.courses.iter();
        let mut years: Vec<i32> = courses.filter_map(|course| course.year).collect();
        years.sort_unstable_by(|a, b| b.cmp(a));
        years.dedup();
        app_school::moodle::months_to_read(&years, today)
            .into_iter()
            .map(|(year, month)| Key::new(Dataset::LmsHistory, format!("{year:04}-{month:02}")))
            .collect()
    }
}

/// Whether `key` is a year's course catalog.
fn is_catalog(key: &Key) -> bool {
    reference::parse_key(&key.key).is_some_and(|(kind, _)| kind == reference::COURSES_KIND)
}

/// Leaves a due key to a due key whose read reads it beside its own
/// ([`read_beside`]), so it is fetched once; that read takes the earlier
/// place of the two. Only an unheld host wanted at least as urgently (tier,
/// then priority) takes it: a visible page waits for one request, not for
/// the host's page too (`d/cy7j2w`). Whether the key was read is its own
/// committed state; the engine answers what was wanted of it when the
/// host's read committed it.
fn read_once(candidates: &mut Vec<Candidate>) {
    let urgency = |candidate: &Candidate| (candidate.tier, Reverse(candidate.priority));
    let mut index = 0;
    while index < candidates.len() {
        let inner = &candidates[index];
        let Some(host) = candidates.iter().position(|host| {
            host.held.is_none()
                && host.beside.as_ref() == Some(&inner.key)
                && urgency(host) <= urgency(inner)
        }) else {
            index += 1;
            continue;
        };
        if urgency(&candidates[host]) == urgency(inner) {
            let (order, stored) = (inner.order, inner.stored);
            let host = &mut candidates[host];
            host.order = host.order.min(order);
            host.stored = host.stored.min(stored);
        }
        candidates.remove(index);
    }
}
