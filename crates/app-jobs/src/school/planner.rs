//! What is due and in which order. Pure over the stored facts ([`Inputs`]),
//! the shell's facts ([`Facts`]) and the school sessions' credential facts
//! ([`Credentials`]), so the rules can be read (and tested) without a runner.
use super::{
    freshness,
    holds::{hold, Credentials, Facts, Held},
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
    Dataset, Due, Key, KeyState, Term,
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
    /// 0 missing, 1 stale; lower is leased first within a priority.
    pub(crate) rank: u8,
    pub(crate) held: Option<Held>,
    pub(crate) group: Group,
    /// What the key reads, in the person's words, for progress.
    pub(crate) title: Option<String>,
    /// Where the key is read from, when the key alone does not say.
    pub(crate) locator: Option<String>,
    pub(crate) depth: Depth,
    /// The key its read also writes, in the same operation.
    pub(crate) beside: Option<Key>,
    pub(crate) front_only: bool,
    /// Whether its run is part of the progress the shells show.
    pub(crate) shown: bool,
}

/// One key's attributes before the rules decide whether it is due.
#[derive(Clone, Debug)]
struct Watch {
    priority: Priority,
    rule: Rule,
    tier: Tier,
    order: usize,
    /// The threshold a visible page renews it at (`freshness::open_threshold`),
    /// the shortest of the pages that show it.
    open: Option<Duration>,
    term: Term,
    scope: Option<String>,
    title: Option<String>,
    locator: Option<String>,
    due: Option<Due>,
}

/// A finder shows only what is stored: on a year with nothing stored it is
/// empty until its catalog lands, so a catalog key never read is read as if
/// the person asked for it. A stored catalog, however old, keeps the view's
/// own priority.
fn first_read(view: &View, key: &Key, inputs: &Inputs) -> bool {
    matches!(view, View::Finder { .. })
        && key.dataset == Dataset::Reference
        && inputs
            .states
            .get(key)
            .is_none_or(|state| state.fetched_at.is_none())
}

/// The base attributes of `key`, or `None` when nothing can read it (a
/// course no longer listed, a reference kind that is off).
fn watch_for(key: &Key, inputs: &Inputs, now: DateTime<Utc>) -> Option<Watch> {
    // The demo scene's school rows are seeded and never read again, so no
    // automatic, page or manual read reaches a school account.
    #[cfg(feature = "demo")]
    if super::keys::profile_of(key.dataset).is_some() {
        return None;
    }
    let mut watch = Watch {
        priority: Priority::Background,
        rule: Rule::Ttl,
        tier: Tier::Automatic,
        order: usize::MAX,
        open: None,
        term: Term::Current,
        scope: None,
        title: None,
        locator: None,
        due: None,
    };
    let course = match key.dataset {
        Dataset::LmsCourse | Dataset::LmsAssign => {
            let id: u64 = key.key.parse().ok().filter(|id| *id > 0)?;
            inputs.course(id)
        }
        _ => None,
    };
    watch.term = freshness::term(key, course, read(&Key::lms_enrolment(), inputs), now)?;
    match key.dataset {
        Dataset::LmsCourse | Dataset::LmsAssign => {
            watch.title = course.map(|course| course.title.clone());
        }
        Dataset::LmsHistory => {}
        Dataset::KyomuPage => watch.title = Some(key.key.clone()),
        Dataset::Reference => {
            match inputs.references.iter().find(|watch| watch.key == *key) {
                Some(reference) => {
                    watch.locator = Some(reference.index_url.clone());
                    watch.due = Some(reference.due);
                }
                // A finder's catalog of a year other than the one viewed
                // (`catalog_keys`): read from the public index, due by its
                // dataset's TTL.
                None => {
                    let (kind, _) = app_rules::freshness::reference::parse_key(&key.key)?;
                    if kind != app_rules::freshness::reference::COURSES_KIND {
                        return None;
                    }
                    watch.locator = Some(app_rules::freshness::reference::PUBLIC_INDEX.into());
                }
            }
            watch.title = Some(key.key.clone());
        }
        Dataset::LmsEnrolment | Dataset::LmsDeadlines | Dataset::Announcements => {}
    }
    Some(watch)
}

/// Keys Core keeps current without being asked, with their priority: an
/// account's once its credentials are saved, the reference files, and the
/// announcements while the app is in the foreground: they are only ever
/// shown there, so a background opportunity never reads them.
fn automatic_keys(inputs: &Inputs, foreground: bool, now: DateTime<Utc>) -> Vec<(Key, Priority)> {
    let mut keys = Vec::new();
    if foreground {
        keys.push((app_local::store::announcements::key(), Priority::Visible));
    }
    if inputs.configured(SchoolAuthProfile::Science) {
        keys.extend(lms_all().map(|key| (key, Priority::Visible)));
        let current = current_lms_term(now);
        for course in &inputs.courses {
            let priority = if lms_course_term(course, current) == Term::Current {
                Priority::Visible
            } else {
                Priority::Background
            };
            keys.extend(course_keys(course.id).map(|key| (key, priority)));
        }
        let today = app_rules::workspace::dates::japan_today(now);
        let mut years: Vec<i32> = inputs
            .courses
            .iter()
            .filter_map(|course| course.year)
            .collect();
        years.sort_unstable_by(|a, b| b.cmp(a));
        years.dedup();
        for (year, month) in app_school::moodle::months_to_read(&years, today) {
            keys.push((
                Key::new(Dataset::LmsHistory, format!("{year:04}-{month:02}")),
                Priority::Background,
            ));
        }
    }
    if inputs.configured(SchoolAuthProfile::TokyoTech) {
        keys.extend(kyomu_keys().into_iter().map(|key| (key, Priority::Visible)));
    }
    // The campus map is read ahead of the other files: the map buttons
    // appear only once it is stored.
    keys.extend(inputs.references.iter().map(|watch| {
        let priority = if app_rules::freshness::reference::raised(&watch.key) {
            Priority::Visible
        } else {
            Priority::Background
        };
        (watch.key.clone(), priority)
    }));
    keys
}

/// Why one rule wants a key.
struct Wanted {
    priority: Priority,
    rule: Rule,
    /// `None` keeps the key's own tier.
    tier: Option<Tier>,
    order: usize,
    open: Option<Duration>,
    scope: Option<String>,
}

impl Wanted {
    fn automatic(priority: Priority) -> Self {
        Self {
            priority,
            rule: Rule::Ttl,
            tier: None,
            order: usize::MAX,
            open: None,
            scope: None,
        }
    }
}

/// Adds `key` as `wanted`; several rules wanting one key keep the strongest
/// of each attribute.
fn want(
    watched: &mut BTreeMap<Key, Watch>,
    key: Key,
    wanted: Wanted,
    inputs: &Inputs,
    now: DateTime<Utc>,
) {
    let merge = |watch: &mut Watch, wanted: Wanted| {
        watch.priority = watch.priority.max(wanted.priority);
        watch.rule = watch.rule.max(wanted.rule);
        if let Some(tier) = wanted.tier {
            watch.tier = watch.tier.min(tier);
        }
        watch.order = watch.order.min(wanted.order);
        watch.open = match (watch.open, wanted.open) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        if wanted.scope.is_some() {
            watch.scope = wanted.scope;
        }
    };
    if let Some(existing) = watched.get_mut(&key) {
        merge(existing, wanted);
        return;
    }
    if let Some(mut watch) = watch_for(&key, inputs, now) {
        watch.priority = Priority::Background;
        watch.rule = Rule::Ttl;
        merge(&mut watch, wanted);
        watched.insert(key, watch);
    }
}

/// Whether `key` is due under its rule: `Some(rank)` (0 missing, 1 stale),
/// with a backoff hold for a visible page's key that failed recently.
fn evaluate(
    key: &Key,
    watch: &Watch,
    state: Option<&KeyState>,
    now: DateTime<Utc>,
) -> Option<(u8, Option<Held>)> {
    let ttl = freshness::ttl(key, watch.term, freshness::busy(state, now));
    let fetched = state.and_then(|state| state.fetched_at);
    if watch.rule == Rule::Manual {
        return Some((u8::from(fetched.is_some()), None));
    }
    let due = watch
        .due
        .unwrap_or_else(|| app_rules::freshness::due(state, ttl, now));
    match due {
        Due::Missing => Some((0, None)),
        Due::Stale => Some((1, None)),
        Due::BackingOff(until) if watch.rule == Rule::Open => {
            Some((u8::from(fetched.is_some()), Some(Held::Backoff { until })))
        }
        Due::BackingOff(_) => None,
        Due::Fresh => {
            // Something it depends on changed (`d/azfvr2`).
            let marked = state
                .and_then(|state| state.due_marks.first())
                .is_some_and(|at| *at <= now);
            let renewed = match (open_window(watch, ttl), fetched) {
                (Some(threshold), Some(fetched)) => now >= fetched + threshold,
                _ => false,
            };
            (marked || renewed).then_some((1, None))
        }
    }
}

/// How old a key on a visible page may get: the page's threshold, never
/// beyond its TTL; `None` for a key no page renews, or one never renewed.
fn open_window(watch: &Watch, ttl: Option<Duration>) -> Option<Duration> {
    let ttl = ttl?;
    watch.open.map(|open| open.min(ttl))
}

/// Every key some rule wants, with its attributes: automatic keys, open
/// pages, refresh presses and the prerequisites they pull forward.
fn watched(
    inputs: &Inputs,
    foreground: bool,
    opens: &[View],
    manual: &HashMap<Key, Option<String>>,
    now: DateTime<Utc>,
) -> BTreeMap<Key, Watch> {
    let mut watched = BTreeMap::new();
    for (key, priority) in automatic_keys(inputs, foreground, now) {
        want(&mut watched, key, Wanted::automatic(priority), inputs, now);
    }
    for view in opens {
        let (keys, priority, rule) = view_keys(view, inputs, now);
        for (order, (key, scope)) in keys.into_iter().enumerate() {
            let priority = if first_read(view, &key, inputs) {
                Priority::Interactive
            } else {
                priority
            };
            let open = (rule == Rule::Open).then(|| {
                let busy = freshness::busy(inputs.states.get(&key), now);
                freshness::open_threshold(view, &key, busy)
            });
            let wanted = Wanted {
                priority,
                rule,
                tier: Some(Tier::Shown),
                order,
                open,
                scope,
            };
            want(&mut watched, key, wanted, inputs, now);
        }
    }
    for (key, scope) in manual {
        let wanted = Wanted {
            priority: Priority::Interactive,
            rule: Rule::Manual,
            tier: Some(Tier::Manual),
            order: 0,
            open: None,
            scope: scope.clone(),
        };
        want(&mut watched, key.clone(), wanted, inputs, now);
    }
    // A key waiting for its prerequisite pulls that forward to its own
    // priority and place: an open course page reads the enrolment list
    // first, on any network the page itself may use.
    let mut waiting: Vec<(Key, Priority, Tier, usize)> = watched
        .iter()
        .filter_map(|(key, watch)| {
            Some((
                missing_prerequisite(key, inputs)?,
                watch.priority,
                watch.tier,
                watch.order,
            ))
        })
        .collect();
    while let Some((key, priority, tier, order)) = waiting.pop() {
        if let Some(prerequisite) = missing_prerequisite(&key, inputs) {
            waiting.push((prerequisite, priority, tier, order));
        }
        let wanted = Wanted {
            priority,
            rule: Rule::Ttl,
            tier: Some(tier),
            order,
            open: None,
            scope: None,
        };
        want(&mut watched, key, wanted, inputs, now);
    }
    watched
}

/// Every due key that is not leased, in lease order: by tier (a press,
/// visible pages, automatic, the catalog), then Interactive first, the
/// page's own order (what it reads first is what the next read relies on,
/// `d/cy7j2w`), missing before stale, then dataset and key order.
/// A key another due key's read reads beside it is left to that read
/// ([`read_once`]).
pub(crate) fn plan(
    inputs: &Inputs,
    facts: &Facts,
    credentials: &Credentials,
    opens: &[View],
    manual: &HashMap<Key, Option<String>>,
    leased: &HashSet<Key>,
    now: DateTime<Utc>,
) -> Vec<Candidate> {
    let watched = watched(inputs, facts.presence.foreground, opens, manual, now);
    let mut candidates: Vec<Candidate> = watched
        .into_iter()
        .filter(|(key, _)| !leased.contains(key))
        .filter_map(|(key, watch)| {
            let (rank, backoff) = evaluate(&key, &watch, inputs.states.get(&key), now)?;
            let depth = if watch.rule == Rule::Manual || rank == 0 {
                Depth::Full
            } else {
                Depth::Light
            };
            let held =
                hold(&key, watch.priority, depth, inputs, facts, credentials, now).or(backoff);
            let group = Group {
                dataset: key.dataset,
                scope: watch.scope.clone(),
                term: matches!(key.dataset, Dataset::LmsCourse | Dataset::LmsAssign).then_some(
                    if watch.term == Term::Current {
                        "current"
                    } else {
                        "past"
                    },
                ),
            };
            Some(Candidate {
                lane: Lane::of(key.dataset),
                tier: watch.tier,
                order: watch.order,
                priority: watch.priority,
                rank,
                held,
                group,
                title: watch.title,
                locator: watch.locator,
                depth,
                beside: read_beside(&key),
                front_only: !can_run_in_background(key.dataset),
                shown: shows_run(key.dataset),
                key,
            })
        })
        .collect();
    read_once(&mut candidates);
    candidates.sort_by(|a, b| {
        (a.tier, Reverse(a.priority), a.order, a.rank, &a.key).cmp(&(
            b.tier,
            Reverse(b.priority),
            b.order,
            b.rank,
            &b.key,
        ))
    });
    candidates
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
            let (order, rank) = (inner.order, inner.rank);
            let host = &mut candidates[host];
            (host.order, host.rank) = (host.order.min(order), host.rank.min(rank));
        }
        candidates.remove(index);
    }
}

/// When the plan next changes by time alone: the earliest moment a wanted
/// key that is fresh now goes stale (its TTL, or an open page's threshold),
/// a backoff ends, or a hold with an end lifts (a paused host, an
/// account's pause). Keys due now are in the plan already; a hold that
/// waits for a fact (the network, the person) has no time.
pub(crate) fn next_due(
    inputs: &Inputs,
    foreground: bool,
    plan: &[Candidate],
    opens: &[View],
    manual: &HashMap<Key, Option<String>>,
    now: DateTime<Utc>,
) -> Option<DateTime<Utc>> {
    let watched = watched(inputs, foreground, opens, manual, now);
    let fresh = watched.iter().filter_map(|(key, watch)| {
        if watch.rule == Rule::Manual {
            return None;
        }
        let state = inputs.states.get(key);
        if let Some(until) = state
            .and_then(|state| state.next_eligible)
            .filter(|until| *until > now)
        {
            return Some(until);
        }
        if key.dataset == Dataset::Reference {
            return inputs
                .references
                .iter()
                .find(|reference| reference.key == *key)
                .and_then(|reference| reference.stale_at);
        }
        let fetched = state.and_then(|state| state.fetched_at)?;
        let marked = state
            .and_then(|state| state.due_marks.iter().find(|at| **at > now))
            .copied();
        let ttl = freshness::ttl(key, watch.term, freshness::busy(state, now));
        let window = open_window(watch, ttl).or(ttl);
        let renewed = window.map(|window| fetched + window).filter(|at| *at > now);
        // A busy key slowing down again makes nothing due: no wake for it.
        [marked, renewed].into_iter().flatten().min()
    });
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
